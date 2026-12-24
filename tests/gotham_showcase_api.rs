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

    let (status, snapshots_body) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/snapshots"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK);
    let snapshot_ids: Vec<&str> = snapshots_body["snapshots"]
        .as_array()
        .expect("snapshots")
        .iter()
        .filter_map(|item| item["id"].as_str())
        .collect();
    assert!(
        snapshot_ids.len() >= 2,
        "showcase needs ≥2 collector snapshots for delta smoke"
    );
    let base_snap = snapshot_ids[snapshot_ids.len() - 1];
    let head_snap = snapshot_ids[0];
    let (status, delta) = get_json(
        &client,
        &base,
        token,
        &format!(
            "/v1/investigations/{case}/snapshots/delta?from={base_snap}&to={head_snap}&max_marking=tlp:amber"
        ),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{delta}");
    assert_eq!(delta["mode"], "source_run", "{delta}");
    assert!(delta["counts"].is_object(), "{delta}");
    assert!(delta["appeared_entities"].is_array(), "{delta}");
    let (status, delta_again) = get_json(
        &client,
        &base,
        token,
        &format!(
            "/v1/investigations/{case}/snapshots/diff?base_id={base_snap}&head_id={head_snap}&max_marking=tlp:amber"
        ),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK);
    assert_eq!(delta, delta_again, "snapshot delta must be deterministic");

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
    assert_eq!(predict["analytical_lead_only"], true, "{predict}");
    assert_eq!(predict["never_auto_link"], true, "{predict}");
    assert_eq!(predict["never_writes_store"], true, "{predict}");
    assert!(
        predict["predictions"][0]["preferential_attachment"]
            .as_f64()
            .is_some(),
        "preferential_attachment metric: {predict}"
    );

    let (status, predict_ceiling) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/graph/predict?max_marking=tlp:clear&limit=10"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{predict_ceiling}");
    assert!(
        predict_ceiling["predictions"].is_array(),
        "{predict_ceiling}"
    );

    let (status, predict_bad_marking) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/graph/predict?max_marking=not-a-marking"),
    )
    .await;
    assert_eq!(
        status,
        reqwest::StatusCode::BAD_REQUEST,
        "{predict_bad_marking}"
    );

    // Graph Structural Analytics Studio backends: centrality / communities / bridges /
    // motifs / cycles / path honor max_marking and reject invalid ceilings.
    let (status, centrality) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/graph/centrality?top=10&max_marking=tlp:amber"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{centrality}");
    assert!(centrality["entities"].is_array(), "{centrality}");
    assert!(
        centrality["entity_count"].as_u64().is_some(),
        "{centrality}"
    );

    let (status, communities) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/graph/communities?min_size=1&max_marking=tlp:amber"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{communities}");
    assert!(communities["communities"].is_array(), "{communities}");

    let (status, bridges) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/graph/bridges?max_marking=tlp:clear"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{bridges}");
    assert!(bridges["bridges"].is_array(), "{bridges}");
    assert!(bridges["articulation_points"].is_array(), "{bridges}");

    let (status, motifs) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/graph/motifs?limit=10&max_marking=tlp:amber"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{motifs}");
    assert!(motifs["triangles"].is_array(), "{motifs}");
    assert!(motifs["stars"].is_array(), "{motifs}");

    let (status, cycles) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/graph/cycles?limit=10&max_marking=tlp:amber"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{cycles}");
    assert!(cycles["cycles"].is_array(), "{cycles}");

    let seed_ref = centrality["entities"][0]["reference"]
        .as_str()
        .expect("centrality seed reference under amber ceiling");
    let (status, path_ceiling) = get_json(
        &client,
        &base,
        token,
        &format!(
            "/v1/investigations/{case}/graph/path?from={seed_ref}&to={seed_ref}&max_marking=tlp:amber"
        ),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{path_ceiling}");
    assert!(path_ceiling["paths"].is_array(), "{path_ceiling}");
    assert_eq!(path_ceiling["paths"][0]["hops"], 0, "{path_ceiling}");

    let (status, structure_bad_marking) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/graph/bridges?max_marking=not-a-marking"),
    )
    .await;
    assert_eq!(
        status,
        reqwest::StatusCode::BAD_REQUEST,
        "{structure_bad_marking}"
    );

    let (status, path_bad_marking) = get_json(
        &client,
        &base,
        token,
        &format!(
            "/v1/investigations/{case}/graph/path?from={seed_ref}&to={seed_ref}&max_marking=purple"
        ),
    )
    .await;
    assert_eq!(
        status,
        reqwest::StatusCode::BAD_REQUEST,
        "{path_bad_marking}"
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

    // Interactive OQL Studio backend: deterministic execution, max_marking filter, SavedView CRUD.
    let oql_ok = client
        .post(format!("{base}/v1/investigations/{case}/oql"))
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(
            serde_json::json!({
                "query": "kind = domain ORDER BY label ASC LIMIT 25"
            })
            .to_string(),
        )
        .send()
        .await
        .expect("oql");
    assert_eq!(oql_ok.status(), reqwest::StatusCode::OK);
    let oql_body: serde_json::Value =
        serde_json::from_slice(&oql_ok.bytes().await.expect("bytes")).expect("json");
    let oql_matches = oql_body["matches"].as_array().expect("oql matches array");
    assert!(
        !oql_matches.is_empty(),
        "showcase should yield domain OQL matches: {oql_body}"
    );
    assert!(
        oql_matches.iter().all(|item| item["kind"] == "domain"),
        "OQL kind filter must be deterministic: {oql_body}"
    );

    let oql_bad_syntax = client
        .post(format!("{base}/v1/investigations/{case}/oql"))
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(serde_json::json!({ "query": "kind = domian" }).to_string())
        .send()
        .await
        .expect("oql bad syntax");
    assert_eq!(oql_bad_syntax.status(), reqwest::StatusCode::BAD_REQUEST);

    let oql_bad_marking = client
        .post(format!("{base}/v1/investigations/{case}/oql"))
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(
            serde_json::json!({
                "query": "degree >= 0 LIMIT 5",
                "max_marking": "tlp:purple"
            })
            .to_string(),
        )
        .send()
        .await
        .expect("oql bad marking");
    assert_eq!(oql_bad_marking.status(), reqwest::StatusCode::BAD_REQUEST);

    let oql_bad_as_of = client
        .post(format!("{base}/v1/investigations/{case}/oql"))
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(
            serde_json::json!({
                "query": "degree >= 0 LIMIT 5",
                "as_of": "not-a-timestamp"
            })
            .to_string(),
        )
        .send()
        .await
        .expect("oql bad as_of");
    assert_eq!(oql_bad_as_of.status(), reqwest::StatusCode::BAD_REQUEST);

    let oql_open = client
        .post(format!("{base}/v1/investigations/{case}/oql"))
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(
            serde_json::json!({
                "query": "degree >= 0 LIMIT 200"
            })
            .to_string(),
        )
        .send()
        .await
        .expect("oql open");
    assert_eq!(oql_open.status(), reqwest::StatusCode::OK);
    let oql_open_body: serde_json::Value =
        serde_json::from_slice(&oql_open.bytes().await.expect("bytes")).expect("json");
    let open_matches = oql_open_body["matches"].as_array().expect("open matches");

    let oql_ceiling = client
        .post(format!("{base}/v1/investigations/{case}/oql"))
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(
            serde_json::json!({
                "query": "degree >= 0 LIMIT 200",
                "max_marking": "tlp:clear"
            })
            .to_string(),
        )
        .send()
        .await
        .expect("oql ceiling");
    assert_eq!(oql_ceiling.status(), reqwest::StatusCode::OK);
    let oql_ceiling_body: serde_json::Value =
        serde_json::from_slice(&oql_ceiling.bytes().await.expect("bytes")).expect("json");
    let ceiling_matches = oql_ceiling_body["matches"]
        .as_array()
        .expect("ceiling matches");
    assert!(
        ceiling_matches.len() <= open_matches.len(),
        "max_marking redaction must not invent matches: open={} ceiling={}",
        open_matches.len(),
        ceiling_matches.len()
    );

    let save_view = client
        .post(format!("{base}/v1/investigations/{case}/views"))
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(
            serde_json::json!({
                "name": "gotham-oql-domains",
                "description": "Showcase OQL Studio saved view",
                "query": "kind = domain LIMIT 25",
                "default_max_marking": "tlp:green"
            })
            .to_string(),
        )
        .send()
        .await
        .expect("save view");
    assert_eq!(save_view.status(), reqwest::StatusCode::OK);
    let saved: serde_json::Value =
        serde_json::from_slice(&save_view.bytes().await.expect("bytes")).expect("json");
    assert_eq!(saved["name"], "gotham-oql-domains");
    assert_eq!(saved["query"], "kind = domain LIMIT 25");

    let (status, listed_views) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/views"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK);
    assert!(
        listed_views["views"]
            .as_array()
            .expect("views")
            .iter()
            .any(|view| view["name"] == "gotham-oql-domains"),
        "saved view must list: {listed_views}"
    );

    let (status, run_view) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/views/gotham-oql-domains/run"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK);
    assert!(
        !run_view["matches"]
            .as_array()
            .expect("run matches")
            .is_empty(),
        "run saved view: {run_view}"
    );

    let delete_view = client
        .delete(format!(
            "{base}/v1/investigations/{case}/views/gotham-oql-domains"
        ))
        .header("Authorization", format!("Bearer {token}"))
        .send()
        .await
        .expect("delete view");
    assert_eq!(delete_view.status(), reqwest::StatusCode::OK);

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
    let open_count = matrix["hypotheses"]
        .as_array()
        .expect("ach hypotheses")
        .len();
    let first_rank = matrix["hypotheses"][0]["rank"]
        .as_u64()
        .expect("leading rank");
    assert_eq!(first_rank, 1, "Heuer ranking starts at 1: {matrix}");
    let (status, matrix_clear) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/hypotheses/matrix?max_marking=tlp:clear"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{matrix_clear}");
    let clear_count = matrix_clear["hypotheses"]
        .as_array()
        .expect("ceiling hypotheses")
        .len();
    assert!(
        clear_count <= open_count,
        "max_marking must not invent hypotheses: open={open_count} ceiling={clear_count}"
    );
    let (status, bad_marking) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/hypotheses/matrix?max_marking=tlp:purple"),
    )
    .await;
    assert_eq!(
        status,
        reqwest::StatusCode::BAD_REQUEST,
        "invalid ACH max_marking: {bad_marking}"
    );
    let (status, corr) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/corroboration?max_marking=tlp:amber"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{corr}");
    assert!(corr["claims"].is_array(), "corroboration claims: {corr}");
    assert!(corr["corroborated"].is_number(), "{corr}");

    let (status, pol) = get_json(
        &client,
        &base,
        token,
        &format!(
            "/v1/investigations/{case}/analytics/pattern-of-life?tz_offset_minutes=0&bucket_secs=86400&z_threshold=2.0"
        ),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{pol}");
    assert!(pol["hour_of_week"].is_array(), "{pol}");
    assert_eq!(
        pol["hour_of_week"].as_array().expect("hour_of_week").len(),
        7,
        "{pol}"
    );
    assert!(pol["bursts"].is_array(), "{pol}");
    assert!(pol["quiet_gaps"].is_array(), "{pol}");
    assert_eq!(pol["analytical_lead_only"], true, "{pol}");
    let (status, pol_again) = get_json(
        &client,
        &base,
        token,
        &format!(
            "/v1/investigations/{case}/analytics/pattern-of-life?tz_offset_minutes=0&bucket_secs=86400&z_threshold=2.0"
        ),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK);
    assert_eq!(pol, pol_again, "pattern-of-life must be deterministic");

    let (status, cooccur) = get_json(
        &client,
        &base,
        token,
        &format!(
            "/v1/investigations/{case}/analytics/co-occurrence?window_secs=3600&min_count=2&limit=25"
        ),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{cooccur}");
    assert!(cooccur["pairs"].is_array(), "{cooccur}");
    assert_eq!(cooccur["analytical_lead_only"], true, "{cooccur}");
    assert_eq!(cooccur["never_auto_link"], true, "{cooccur}");
    assert_eq!(cooccur["never_writes_store"], true, "{cooccur}");
    let (status, cooccur_again) = get_json(
        &client,
        &base,
        token,
        &format!(
            "/v1/investigations/{case}/analytics/co-occurrence?window_secs=3600&min_count=2&limit=25"
        ),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK);
    assert_eq!(
        cooccur, cooccur_again,
        "co-occurrence must be deterministic"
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

    let (status, timeline) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/timeline?limit=100"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{timeline}");
    assert!(timeline["events"].as_array().is_some(), "{timeline}");
    assert!(timeline["track_counts"].is_object(), "{timeline}");
    assert!(timeline["buckets"].as_array().is_some(), "{timeline}");
    assert!(
        timeline["total_matching"].as_u64().unwrap_or(0) > 0,
        "showcase timeline should be non-empty: {timeline}"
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

#[tokio::test]
async fn gotham_showcase_watch_alert_triage_lifecycle() {
    let directory = tempfile::tempdir().expect("tempdir");
    let token = "gotham-watch-token";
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

    let created = client
        .post(format!("{base}/v1/investigations/{case}/watches"))
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(
            r#"{"name":"showcase-domains","severity":"high","condition":{"type":"oql_match_count","query":"kind = domain","min_matches":1},"enabled":true}"#,
        )
        .send()
        .await
        .expect("create watch");
    assert_eq!(created.status(), reqwest::StatusCode::OK);
    let created_body: serde_json::Value =
        serde_json::from_slice(&created.bytes().await.expect("bytes")).expect("json");
    let rule_id = created_body["id"].as_str().expect("rule id").to_string();

    let toggled = client
        .patch(format!("{base}/v1/investigations/{case}/watches/{rule_id}"))
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(r#"{"enabled":false}"#)
        .send()
        .await
        .expect("disable");
    assert_eq!(toggled.status(), reqwest::StatusCode::OK);
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&toggled.bytes().await.expect("bytes"))
            .expect("json")["enabled"],
        false
    );
    let enabled = client
        .patch(format!("{base}/v1/investigations/{case}/watches/{rule_id}"))
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(r#"{"enabled":true}"#)
        .send()
        .await
        .expect("enable");
    assert_eq!(enabled.status(), reqwest::StatusCode::OK);

    let evaluated = client
        .post(format!("{base}/v1/investigations/{case}/watches/evaluate"))
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body("{}")
        .send()
        .await
        .expect("evaluate");
    assert_eq!(evaluated.status(), reqwest::StatusCode::OK);
    let evaluated_body: serde_json::Value =
        serde_json::from_slice(&evaluated.bytes().await.expect("bytes")).expect("json");
    assert!(
        evaluated_body["created_alerts"].as_u64().unwrap_or(0) >= 1,
        "{evaluated_body}"
    );
    let reevaluated = client
        .post(format!("{base}/v1/investigations/{case}/watches/evaluate"))
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body("{}")
        .send()
        .await
        .expect("reevaluate");
    assert_eq!(reevaluated.status(), reqwest::StatusCode::OK);
    let reevaluated_body: serde_json::Value =
        serde_json::from_slice(&reevaluated.bytes().await.expect("bytes")).expect("json");
    assert_eq!(reevaluated_body["created_alerts"], 0);
    assert!(
        reevaluated_body["deduped_alerts"].as_u64().unwrap_or(0) >= 1,
        "{reevaluated_body}"
    );

    let alerts = client
        .get(format!(
            "{base}/v1/investigations/{case}/alerts?status=open"
        ))
        .header("Authorization", format!("Bearer {token}"))
        .send()
        .await
        .expect("alerts");
    assert_eq!(alerts.status(), reqwest::StatusCode::OK);
    let alerts_body: serde_json::Value =
        serde_json::from_slice(&alerts.bytes().await.expect("bytes")).expect("json");
    let alert_id = alerts_body["alerts"]
        .as_array()
        .expect("alerts")
        .iter()
        .find(|alert| alert["rule_id"].as_str() == Some(rule_id.as_str()))
        .and_then(|alert| alert["id"].as_str())
        .expect("showcase-domains alert")
        .to_string();

    let triaged = client
        .post(format!(
            "{base}/v1/investigations/{case}/alerts/{alert_id}/triage"
        ))
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(r#"{"status":"acknowledged","note":"gotham triage"}"#)
        .send()
        .await
        .expect("triage");
    assert_eq!(triaged.status(), reqwest::StatusCode::OK);
    let triaged_body: serde_json::Value =
        serde_json::from_slice(&triaged.bytes().await.expect("bytes")).expect("json");
    assert_eq!(triaged_body["status"], "acknowledged");
    assert_eq!(triaged_body["triage_note"], "gotham triage");

    let resolved = client
        .post(format!(
            "{base}/v1/investigations/{case}/alerts/{alert_id}/triage"
        ))
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(r#"{"status":"resolved","note":"closed after review"}"#)
        .send()
        .await
        .expect("resolve");
    assert_eq!(resolved.status(), reqwest::StatusCode::OK);

    let audit = client
        .get(format!("{base}/v1/investigations/{case}/audit"))
        .header("Authorization", format!("Bearer {token}"))
        .send()
        .await
        .expect("audit");
    assert_eq!(audit.status(), reqwest::StatusCode::OK);
    let audit_body: serde_json::Value =
        serde_json::from_slice(&audit.bytes().await.expect("bytes")).expect("json");
    let kinds: Vec<&str> = audit_body["audit"]
        .as_array()
        .expect("audit")
        .iter()
        .filter_map(|entry| entry["kind"].as_str())
        .collect();
    assert!(kinds.contains(&"watch_rule_created"));
    assert!(kinds.contains(&"watch_rule_updated"));
    assert!(kinds.contains(&"alert_triggered"));
    assert!(kinds.contains(&"alert_triaged"));

    let deleted = client
        .delete(format!("{base}/v1/investigations/{case}/watches/{rule_id}"))
        .header("Authorization", format!("Bearer {token}"))
        .send()
        .await
        .expect("delete");
    assert_eq!(deleted.status(), reqwest::StatusCode::OK);
}

#[tokio::test]
async fn gotham_showcase_case_timeline_studio_api() {
    let directory = tempfile::tempdir().expect("tempdir");
    let token = "gotham-timeline-token";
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

    let (status, body) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/timeline?order=desc&limit=250"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{body}");
    let events = body["events"].as_array().expect("events");
    assert!(!events.is_empty(), "multi-track timeline empty: {body}");
    assert!(body["track_counts"]["observation"].as_u64().is_some());
    assert!(body["track_counts"]["snapshot"].as_u64().unwrap_or(0) >= 1);
    assert!(!body["buckets"].as_array().expect("buckets").is_empty());
    assert_eq!(body["axis"], "recorded");
    assert_eq!(body["order"], "desc");

    let (status, recorded) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/timeline?axis=recorded&tracks=snapshot&limit=50"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{recorded}");
    assert!(
        recorded["events"]
            .as_array()
            .expect("events")
            .iter()
            .all(|event| event["track"] == "snapshot"),
        "{recorded}"
    );

    let (status, valid_axis) = get_json(
        &client,
        &base,
        token,
        &format!(
            "/v1/investigations/{case}/timeline?axis=valid&tracks=observation,assertion&limit=50"
        ),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{valid_axis}");
    assert!(
        valid_axis["events"]
            .as_array()
            .expect("events")
            .iter()
            .all(|event| {
                event["timestamp_kind"] == "valid" || event["timestamp_kind"] == "recorded"
            }),
        "{valid_axis}"
    );

    let (status, entities) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/entities"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK);
    let entity_id = entities["entities"][0]["id"].as_str().expect("entity id");
    let (status, focused) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/timeline?entity_id={entity_id}&limit=100"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{focused}");
    for event in focused["events"].as_array().expect("events") {
        let ids = event["entity_ids"].as_array().expect("entity_ids");
        assert!(
            ids.iter().any(|id| id.as_str() == Some(entity_id)),
            "entity filter leaked unrelated event: {event}"
        );
    }

    let (status, redacted) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/timeline?max_marking=tlp:clear&limit=250"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{redacted}");
    let clear_total = redacted["total_matching"].as_u64().unwrap_or(0);
    let full_total = body["total_matching"].as_u64().unwrap_or(0);
    assert!(
        clear_total <= full_total,
        "tlp:clear ceiling must not expand timeline ({clear_total} > {full_total})"
    );
    for event in redacted["events"].as_array().expect("events") {
        let marking = event["marking"].as_str().unwrap_or_default();
        assert!(
            marking == "tlp:clear" || marking == "unmarked",
            "ceiling leak: {event}"
        );
    }

    let (status, missing) = get_json(
        &client,
        &base,
        token,
        "/v1/investigations/00000000-0000-0000-0000-000000000099/timeline",
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::NOT_FOUND, "{missing}");

    // Empty store must not resolve the showcase case id (cross-store isolation).
    let empty_store = Store::open_in_memory().expect("empty store");
    let empty_router = router_with_ui(empty_store, token, "127.0.0.1".into(), None, true);
    let empty_base = spawn_router(empty_router).await;
    let (status, cross) = get_json(
        &client,
        &empty_base,
        token,
        &format!("/v1/investigations/{case}/timeline"),
    )
    .await;
    assert_eq!(
        status,
        reqwest::StatusCode::NOT_FOUND,
        "cross-investigation isolation failed: {cross}"
    );

    let (status, bad_axis) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/timeline?axis=sideways"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::BAD_REQUEST, "{bad_axis}");
}

#[tokio::test]
async fn gotham_showcase_playbook_studio_api() {
    let directory = tempfile::tempdir().expect("tempdir");
    let token = "gotham-playbook-token";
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

    let (status, catalog) = get_json(&client, &base, token, "/v1/playbooks").await;
    assert_eq!(status, reqwest::StatusCode::OK, "{catalog}");
    assert_eq!(catalog["passive_only"], true);
    let playbooks = catalog["playbooks"].as_array().expect("playbooks");
    assert!(playbooks.len() >= 4, "{catalog}");
    for entry in playbooks {
        assert_eq!(entry["passive_only"], true, "{entry}");
        assert!(entry["executable"].as_bool().unwrap_or(false), "{entry}");
        let steps = entry["steps"].as_array().expect("steps");
        assert!(!steps.is_empty(), "{entry}");
        for step in steps {
            assert_eq!(step["mode"], "passive", "{step}");
            assert_eq!(step["safety"], "ok", "{step}");
            assert!(step["blocked_reason"].is_null(), "{step}");
        }
    }
    assert!(
        playbooks.iter().any(|entry| entry["id"] == "domain-infra"),
        "{catalog}"
    );

    let (status, case_catalog) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/playbooks"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{case_catalog}");
    assert_eq!(
        case_catalog["playbooks"]
            .as_array()
            .map(|items| items.len()),
        catalog["playbooks"].as_array().map(|items| items.len())
    );

    let (status, entities_body) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/entities"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{entities_body}");
    let domain_ids: Vec<&str> = entities_body["entities"]
        .as_array()
        .expect("entities")
        .iter()
        .filter(|entity| entity["kind"].as_str() == Some("domain"))
        .filter_map(|entity| entity["id"].as_str())
        .collect();
    assert!(
        !domain_ids.is_empty(),
        "showcase needs domain entities for playbook plan"
    );

    let plan = client
        .post(format!(
            "{base}/v1/investigations/{case}/playbooks/domain-infra/plan"
        ))
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body("{}")
        .send()
        .await
        .expect("plan");
    assert_eq!(plan.status(), reqwest::StatusCode::OK);
    let plan_body: serde_json::Value =
        serde_json::from_slice(&plan.bytes().await.expect("bytes")).expect("json");
    assert_eq!(plan_body["zero_writeback"], true);
    assert_eq!(plan_body["passive_only"], true);
    assert_eq!(plan_body["passive_safety"]["ok"], true);
    assert!(
        plan_body["matched_entity_count"].as_u64().unwrap_or(0) >= 1,
        "{plan_body}"
    );
    assert!(
        plan_body["estimated_step_count"].as_u64().unwrap_or(0) >= 1,
        "{plan_body}"
    );
    let steps = plan_body["steps"].as_array().expect("plan steps");
    assert!(
        steps.iter().any(|step| {
            step["collector_or_tool"].as_str() == Some("dns")
                && step["expected_provenance"].as_str() == Some("COL")
                && step["mode"] == "passive"
        }),
        "{plan_body}"
    );

    let ceiling_plan = client
        .post(format!(
            "{base}/v1/investigations/{case}/playbooks/domain-infra/plan"
        ))
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(r#"{"max_marking":"tlp:clear"}"#)
        .send()
        .await
        .expect("ceiling plan");
    assert_eq!(ceiling_plan.status(), reqwest::StatusCode::OK);
    let ceiling_body: serde_json::Value =
        serde_json::from_slice(&ceiling_plan.bytes().await.expect("bytes")).expect("json");
    assert!(
        ceiling_body["matched_entity_count"].as_u64().unwrap_or(0)
            <= plan_body["matched_entity_count"].as_u64().unwrap_or(0),
        "ceiling must not increase matches: {ceiling_body} vs {plan_body}"
    );
    assert_eq!(ceiling_body["max_marking"], "tlp:clear");

    let dry_run = client
        .post(format!(
            "{base}/v1/investigations/{case}/playbooks/mail-policy/run"
        ))
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(r#"{"dry_run":true}"#)
        .send()
        .await
        .expect("dry run");
    assert_eq!(dry_run.status(), reqwest::StatusCode::OK);
    let dry_body: serde_json::Value =
        serde_json::from_slice(&dry_run.bytes().await.expect("bytes")).expect("json");
    assert_eq!(dry_body["dry_run"], true);
    assert_eq!(dry_body["executed"], false);
    assert_eq!(dry_body["plan"]["zero_writeback"], true);

    let live_refused = client
        .post(format!(
            "{base}/v1/investigations/{case}/playbooks/mail-policy/run"
        ))
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(r#"{"dry_run":false}"#)
        .send()
        .await
        .expect("live refused");
    assert_eq!(live_refused.status(), reqwest::StatusCode::BAD_REQUEST);
    let live_body: serde_json::Value =
        serde_json::from_slice(&live_refused.bytes().await.expect("bytes")).expect("json");
    let live_error = live_body["error"].as_str().unwrap_or_default();
    assert!(
        live_error.contains("dry_run=true") || live_error.contains("active"),
        "{live_body}"
    );

    let (status, history) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/playbooks/runs?max_marking=tlp:clear"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{history}");
    assert!(history["playbook_runs"].as_array().is_some(), "{history}");
    assert!(
        history["collector_snapshots"].as_array().is_some(),
        "{history}"
    );

    let unknown_playbook = client
        .post(format!(
            "{base}/v1/investigations/{case}/playbooks/not-a-real-playbook/plan"
        ))
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body("{}")
        .send()
        .await
        .expect("unknown playbook");
    assert_eq!(unknown_playbook.status(), reqwest::StatusCode::NOT_FOUND);

    let missing_case = client
        .post(format!(
            "{base}/v1/investigations/00000000-0000-0000-0000-000000000099/playbooks/domain-infra/plan"
        ))
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body("{}")
        .send()
        .await
        .expect("missing case");
    assert_eq!(missing_case.status(), reqwest::StatusCode::NOT_FOUND);

    let empty_store = Store::open_in_memory().expect("empty store");
    let empty_router = router_with_ui(empty_store, token, "127.0.0.1".into(), None, true);
    let empty_base = spawn_router(empty_router).await;
    let (status, cross) = get_json(
        &client,
        &empty_base,
        token,
        &format!("/v1/investigations/{case}/playbooks"),
    )
    .await;
    assert_eq!(
        status,
        reqwest::StatusCode::NOT_FOUND,
        "cross-investigation isolation failed: {cross}"
    );
    let (status, cross_runs) = get_json(
        &client,
        &empty_base,
        token,
        &format!("/v1/investigations/{case}/playbooks/runs"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::NOT_FOUND, "{cross_runs}");
}

#[tokio::test]
async fn gotham_showcase_stix_studio_preview_import_and_isolation() {
    let directory = tempfile::tempdir().expect("tempdir");
    let token = "gotham-stix-token";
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

    let (status, preview) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case_id}/stix/preview"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{preview}");
    assert_eq!(preview["bundle"]["type"], "bundle");
    assert_eq!(preview["bundle"]["spec_version"], "2.1");
    assert_eq!(preview["summary"]["tlp_compliant"], true);
    assert!(preview["summary"]["total_objects"].as_u64().unwrap_or(0) > 0);
    assert!(
        !preview["indicators"]
            .as_array()
            .expect("indicators")
            .is_empty()
    );

    let (status, redacted) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case_id}/stix/preview?max_marking=tlp:clear"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{redacted}");
    assert_eq!(redacted["summary"]["max_marking_applied"], "tlp:clear");
    assert_eq!(redacted["summary"]["tlp_compliant"], true);
    let full_total = preview["summary"]["total_objects"].as_u64().unwrap_or(0);
    let clear_total = redacted["summary"]["total_objects"].as_u64().unwrap_or(0);
    assert!(
        clear_total <= full_total,
        "tlp:clear ceiling must not expand the STIX bundle ({clear_total} > {full_total})"
    );

    let (status, bad_marking) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case_id}/stix/preview?max_marking=secret"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::BAD_REQUEST, "{bad_marking}");

    let import_bundle = serde_json::json!({
        "type": "bundle",
        "id": "bundle--gotham-stix",
        "spec_version": "2.1",
        "objects": [
            {
                "type": "marking-definition",
                "spec_version": "2.1",
                "id": "marking-definition--34098fce-860f-48ae-8e50-ebd3cc5e41da",
                "created": "2017-01-20T00:00:00.000Z",
                "definition_type": "tlp",
                "name": "TLP:GREEN",
                "definition": { "tlp": "green" }
            },
            {
                "type": "domain-name",
                "spec_version": "2.1",
                "id": "domain-name--dup",
                "value": "northbridge.example",
                "object_marking_refs": ["marking-definition--34098fce-860f-48ae-8e50-ebd3cc5e41da"]
            },
            {
                "type": "domain-name",
                "spec_version": "2.1",
                "id": "domain-name--fresh",
                "value": "gotham-stix-fresh.example",
                "object_marking_refs": ["marking-definition--34098fce-860f-48ae-8e50-ebd3cc5e41da"]
            },
            {
                "type": "campaign",
                "spec_version": "2.1",
                "id": "campaign--skip",
                "name": "skip"
            }
        ]
    });

    let dry_run = client
        .post(format!(
            "{base}/v1/investigations/{case_id}/stix/import/preview"
        ))
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(
            serde_json::json!({
                "bundle": import_bundle,
                "source_label": "gotham-stix-dry-run",
                "provenance": "external"
            })
            .to_string(),
        )
        .send()
        .await
        .expect("stix import preview");
    assert_eq!(dry_run.status(), reqwest::StatusCode::OK);
    let dry_body: serde_json::Value =
        serde_json::from_slice(&dry_run.bytes().await.expect("dry bytes")).expect("dry json");
    assert_eq!(dry_body["zero_writeback"], true, "{dry_body}");
    assert_eq!(dry_body["provenance"], "external", "{dry_body}");
    assert_eq!(dry_body["never_auto_merge"], true, "{dry_body}");
    assert!(
        dry_body["candidates"]
            .as_array()
            .expect("candidates")
            .iter()
            .all(|item| item["provenance"] == "EXT"),
        "{dry_body}"
    );
    assert!(
        dry_body["potential_duplicates"]
            .as_array()
            .expect("duplicates")
            .iter()
            .any(|item| item["value"] == "northbridge.example"),
        "{dry_body}"
    );
    assert!(
        dry_body["skipped"]
            .as_array()
            .expect("skipped")
            .iter()
            .any(|item| item["stix_type"] == "campaign"),
        "{dry_body}"
    );

    let (status, entities_before) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case_id}/entities"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{entities_before}");
    let before_count = entities_before["entities"]
        .as_array()
        .map(|items| items.len())
        .unwrap_or(0);
    assert!(
        !entities_before["entities"]
            .as_array()
            .expect("entities")
            .iter()
            .any(|item| item["value"] == "gotham-stix-fresh.example"),
        "dry-run must not write: {entities_before}"
    );

    let malformed = client
        .post(format!(
            "{base}/v1/investigations/{case_id}/stix/import/preview"
        ))
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(r#"{"bundle":"{not-json"}"#)
        .send()
        .await
        .expect("malformed");
    assert_eq!(malformed.status(), reqwest::StatusCode::BAD_REQUEST);

    let stix1 = client
        .post(format!(
            "{base}/v1/investigations/{case_id}/stix/import/preview"
        ))
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(
            serde_json::json!({
                "bundle": { "type": "bundle", "spec_version": "2.0", "objects": [] }
            })
            .to_string(),
        )
        .send()
        .await
        .expect("stix1");
    assert_eq!(stix1.status(), reqwest::StatusCode::BAD_REQUEST);

    let commit = client
        .post(format!(
            "{base}/v1/investigations/{case_id}/stix/import/commit"
        ))
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(
            serde_json::json!({
                "bundle": import_bundle,
                "source_label": "gotham-stix-commit",
                "provenance": "external",
                "confirm": true
            })
            .to_string(),
        )
        .send()
        .await
        .expect("commit");
    assert_eq!(commit.status(), reqwest::StatusCode::CREATED);
    let commit_body: serde_json::Value =
        serde_json::from_slice(&commit.bytes().await.expect("commit bytes")).expect("commit json");
    assert_eq!(commit_body["provenance"], "external", "{commit_body}");
    assert_eq!(commit_body["never_auto_merge"], true, "{commit_body}");
    assert!(
        commit_body["audit_hash"].as_str().unwrap_or("").len() >= 32,
        "{commit_body}"
    );

    let (status, entities_after) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case_id}/entities"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{entities_after}");
    let after_entities = entities_after["entities"].as_array().expect("entities");
    assert!(after_entities.len() > before_count);
    let fresh = after_entities
        .iter()
        .find(|item| item["value"] == "gotham-stix-fresh.example")
        .expect("fresh entity");
    assert_eq!(fresh["provenance"], "external");
    let duplicate = after_entities
        .iter()
        .find(|item| item["value"] == "northbridge.example")
        .expect("existing domain");
    assert_ne!(
        duplicate["id"], fresh["id"],
        "duplicate must stay a distinct existing identity"
    );

    let (status, audit) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case_id}/audit"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{audit}");
    let audit_entries = audit["audit"].as_array().expect("audit");
    assert!(
        audit_entries
            .iter()
            .any(|entry| entry["kind"] == "stix_import_commit"),
        "{audit}"
    );

    let (status, missing) = get_json(
        &client,
        &base,
        token,
        "/v1/investigations/00000000-0000-0000-0000-000000000099/stix/preview",
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::NOT_FOUND, "{missing}");

    let empty_store = Store::open_in_memory().expect("empty store");
    let empty_router = router_with_ui(empty_store, token, "127.0.0.1".into(), None, true);
    let empty_base = spawn_router(empty_router).await;
    let (status, cross) = get_json(
        &client,
        &empty_base,
        token,
        &format!("/v1/investigations/{case_id}/stix/preview"),
    )
    .await;
    assert_eq!(
        status,
        reqwest::StatusCode::NOT_FOUND,
        "cross-investigation isolation failed: {cross}"
    );
}

#[tokio::test]
async fn gotham_showcase_geo_map_studio() {
    let directory = tempfile::tempdir().expect("tempdir");
    let token = "gotham-geo-studio-token";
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

    let (status, studio) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case_id}/geo/studio"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{studio}");
    assert_eq!(studio["radius_km"], 50.0);
    assert!(
        studio["points"].as_array().expect("points").len() >= 4,
        "showcase mapped points: {studio}"
    );
    assert!(
        !studio["clusters"].as_array().expect("clusters").is_empty(),
        "NYC co-location cluster: {studio}"
    );
    assert!(
        studio["countries"]
            .as_array()
            .expect("countries")
            .iter()
            .any(|row| row["key"] == "US"),
        "{studio}"
    );
    assert_eq!(studio["geojson"]["type"], "FeatureCollection");

    let (status, tight) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case_id}/geo/studio?radius_km=10"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{tight}");
    let (status, tight_again) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case_id}/geo/studio?radius_km=10"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{tight_again}");
    assert_eq!(tight["clusters"], tight_again["clusters"]);

    let (status, redacted) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case_id}/geo/studio?max_marking=tlp:green"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{redacted}");
    for point in redacted["points"].as_array().expect("points") {
        let marking = point["marking"].as_str().unwrap_or_default();
        assert!(
            marking == "tlp:green" || marking == "tlp:clear" || marking == "unmarked",
            "ceiling leak: {point}"
        );
        assert_ne!(point["label"], "London edge", "{point}");
        assert_ne!(point["ip"], "192.0.2.20", "{point}");
    }

    let (status, as_of) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case_id}/geo/studio?as_of=2020-01-01T00:00:00Z"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{as_of}");
    assert!(
        as_of["points"].as_array().expect("points").len()
            <= studio["points"].as_array().expect("points").len()
    );
    assert_eq!(
        as_of["arcs"].as_array().expect("arcs").len(),
        0,
        "relationships valid_from after 2020 must drop: {as_of}"
    );

    let (status, known_at) = get_json(
        &client,
        &base,
        token,
        &format!(
            "/v1/investigations/{case_id}/geo/studio?as_of=2020-01-01T00:00:00Z&known_at=2020-01-01T00:00:00Z"
        ),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{known_at}");
    assert_eq!(
        known_at["points"].as_array().expect("points").len(),
        0,
        "known_at before assertions must not leak coordinates: {known_at}"
    );
    let known_blob = known_at.to_string();
    for needle in [
        "40.7580",
        "192.0.2.10",
        "192.0.2.20",
        "London edge",
        "NYC edge",
    ] {
        assert!(
            !known_blob.contains(needle),
            "as-of leak of {needle}: {known_at}"
        );
    }

    let (status, bad_radius) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case_id}/geo/studio?radius_km=0.2"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::BAD_REQUEST, "{bad_radius}");

    let (status, missing) = get_json(
        &client,
        &base,
        token,
        "/v1/investigations/00000000-0000-0000-0000-000000000099/geo/studio",
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::NOT_FOUND, "{missing}");

    let empty_store = Store::open_in_memory().expect("empty store");
    let empty_router = router_with_ui(empty_store, token, "127.0.0.1".into(), None, true);
    let empty_base = spawn_router(empty_router).await;
    let (status, cross) = get_json(
        &client,
        &empty_base,
        token,
        &format!("/v1/investigations/{case_id}/geo/studio"),
    )
    .await;
    assert_eq!(
        status,
        reqwest::StatusCode::NOT_FOUND,
        "cross-investigation isolation failed: {cross}"
    );
}

async fn post_json(
    client: &reqwest::Client,
    base: &str,
    token: &str,
    path: &str,
    body: serde_json::Value,
) -> (reqwest::StatusCode, serde_json::Value) {
    let response = client
        .post(format!("{base}{path}"))
        .header("Authorization", format!("Bearer {token}"))
        .header("content-type", "application/json")
        .body(body.to_string())
        .send()
        .await
        .expect("request");
    let status = response.status();
    let bytes = response.bytes().await.expect("bytes");
    let parsed: serde_json::Value =
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
    (status, parsed)
}

#[tokio::test]
async fn gotham_showcase_proposal_studio() {
    let directory = tempfile::tempdir().expect("tempdir");
    let token = "gotham-proposal-studio-token";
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

    let (status, findings_before) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/findings"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{findings_before}");
    let finding_count_before = findings_before["findings"]
        .as_array()
        .expect("findings")
        .len();

    let (status, studio) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/proposals/studio"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{studio}");
    assert_eq!(studio["kpis"]["zero_silent_writeback"], true);
    assert_eq!(studio["kpis"]["ai_never_relabelled_col"], true);
    assert!(studio["kpis"]["pending"].as_u64().unwrap_or(0) >= 1);
    let cards = studio["proposals"].as_array().expect("proposals");
    assert!(!cards.is_empty(), "{studio}");
    assert_eq!(cards[0]["provenance_badge"], "AI");
    assert!(cards[0]["diff"]["before"].is_array());
    assert!(cards[0]["diff"]["after"].is_array());

    let (status, findings_after_view) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/findings"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK);
    assert_eq!(
        findings_after_view["findings"]
            .as_array()
            .expect("findings")
            .len(),
        finding_count_before,
        "studio GET must not write findings"
    );

    let (status, listed) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/proposals"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{listed}");
    assert!(!listed.as_array().expect("legacy list").is_empty());

    for path in [
        format!("/v1/investigations/{case}/proposals/studio?status=maybe"),
        format!("/v1/investigations/{case}/proposals/studio?kind=spaceship"),
        format!("/v1/investigations/{case}/proposals/studio?min_confidence=1.5"),
        format!("/v1/investigations/{case}/proposals/studio?max_marking=purple"),
    ] {
        let (status, body) = get_json(&client, &base, token, &path).await;
        assert_eq!(status, reqwest::StatusCode::BAD_REQUEST, "{path} {body}");
    }

    let (status, missing) = get_json(
        &client,
        &base,
        token,
        "/v1/investigations/00000000-0000-0000-0000-000000000099/proposals/studio",
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::NOT_FOUND, "{missing}");

    let (status, proposed) = post_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/actions"),
        serde_json::json!({
            "actions": [{
                "action": "LINK_ENTITY",
                "from": "Alex Rivera",
                "to": "northbridge.example",
                "relation": "associated_with"
            }]
        }),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::ACCEPTED, "{proposed}");
    let hidden_id = proposed["proposals"][0]["id"]
        .as_str()
        .expect("hidden proposal id")
        .to_string();

    let (status, redacted) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/proposals/studio?max_marking=tlp:green"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{redacted}");
    let redacted_text = redacted.to_string();
    assert!(
        !redacted_text.contains("Alex Rivera"),
        "TLP redaction leaked hidden entity: {redacted_text}"
    );
    assert!(
        redacted["kpis"]["redacted_count"].as_u64().unwrap_or(0) >= 1,
        "{redacted}"
    );

    let pending_id = cards[0]["id"].as_str().expect("pending id").to_string();
    let (status, unconfirmed) = post_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/proposals/batch-decide"),
        serde_json::json!({
            "confirm": false,
            "decision": "approve",
            "proposal_ids": [pending_id]
        }),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::BAD_REQUEST, "{unconfirmed}");

    let (status, unknown_batch) = post_json(
        &client,
        &base,
        token,
        "/v1/investigations/00000000-0000-0000-0000-000000000099/proposals/batch-decide",
        serde_json::json!({
            "confirm": true,
            "decision": "reject",
            "proposal_ids": [hidden_id]
        }),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::NOT_FOUND, "{unknown_batch}");

    let (status, approved) = post_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/proposals/{pending_id}/approve"),
        serde_json::json!({}),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{approved}");
    assert_eq!(approved["status"], "accepted");

    let (status, findings_after) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/findings"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{findings_after}");
    let approved_finding = findings_after["findings"]
        .as_array()
        .expect("findings")
        .iter()
        .find(|item| item["title"] == "Confirm shared operator across NYC and London PoPs")
        .expect("approved finding");
    assert_eq!(approved_finding["provenance"], "agent");

    let (status, decided_studio) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/proposals/studio?status=approved"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{decided_studio}");
    assert!(
        decided_studio["proposals"]
            .as_array()
            .expect("approved cards")
            .iter()
            .any(|card| card["id"] == pending_id && card["studio_status"] == "approved")
    );

    let (status, batch) = post_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/proposals/batch-decide"),
        serde_json::json!({
            "confirm": true,
            "decision": "reject",
            "proposal_ids": [hidden_id],
            "rationale": "not the same operator"
        }),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{batch}");
    assert_eq!(batch["succeeded"], 1);

    let (status, audit) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/audit"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{audit}");
    let kinds: Vec<&str> = audit["audit"]
        .as_array()
        .expect("audit")
        .iter()
        .filter_map(|entry| entry["kind"].as_str())
        .collect();
    assert!(kinds.contains(&"action_accepted"), "{audit}");
    assert!(kinds.contains(&"action_rejected"), "{audit}");
}

#[tokio::test]
async fn gotham_showcase_resolution_studio() {
    let directory = tempfile::tempdir().expect("tempdir");
    let token = "gotham-resolution-studio-token";
    let (mut store, case_id) = import_showcase_store(directory.path());
    let investigation_id = uuid::Uuid::parse_str(&case_id).expect("case uuid");

    let left = store
        .add_entity(
            investigation_id,
            os_int::model::EntityKind::Person,
            "Jordan Hale",
            os_int::model::Provenance::Analyst,
            None,
        )
        .expect("left person");
    let right = store
        .add_entity(
            investigation_id,
            os_int::model::EntityKind::Person,
            "Hale, Jordan",
            os_int::model::Provenance::Analyst,
            None,
        )
        .expect("right person");
    store
        .assert_property(
            investigation_id,
            os_int::model::NewPropertyAssertion::new(
                left,
                "marking",
                "tlp:green",
                os_int::model::Provenance::Analyst,
            ),
        )
        .expect("left marking");
    store
        .assert_property(
            investigation_id,
            os_int::model::NewPropertyAssertion::new(
                right,
                "marking",
                "tlp:green",
                os_int::model::Provenance::Analyst,
            ),
        )
        .expect("right marking");
    store
        .assert_property(
            investigation_id,
            os_int::model::NewPropertyAssertion::new(
                left,
                "email",
                "jordan@examplecorp.com",
                os_int::model::Provenance::Collected,
            )
            .with_admiralty(os_int::model::AdmiraltyRating::parse("A1").ok()),
        )
        .expect("left email");
    store
        .assert_property(
            investigation_id,
            os_int::model::NewPropertyAssertion::new(
                right,
                "email",
                "jordan@examplecorp.com",
                os_int::model::Provenance::External,
            )
            .with_admiralty(os_int::model::AdmiraltyRating::parse("B2").ok()),
        )
        .expect("right email");

    let hidden_left = store
        .add_entity(
            investigation_id,
            os_int::model::EntityKind::Person,
            "Vault Alias",
            os_int::model::Provenance::Analyst,
            None,
        )
        .expect("hidden left");
    let hidden_right = store
        .add_entity(
            investigation_id,
            os_int::model::EntityKind::Person,
            "Alias, Vault",
            os_int::model::Provenance::Analyst,
            None,
        )
        .expect("hidden right");
    store
        .assert_property(
            investigation_id,
            os_int::model::NewPropertyAssertion::new(
                hidden_left,
                "marking",
                "tlp:amber",
                os_int::model::Provenance::Analyst,
            ),
        )
        .expect("hidden left marking");
    store
        .assert_property(
            investigation_id,
            os_int::model::NewPropertyAssertion::new(
                hidden_right,
                "marking",
                "tlp:amber",
                os_int::model::Provenance::Analyst,
            ),
        )
        .expect("hidden right marking");

    let org_keep = store
        .add_entity(
            investigation_id,
            os_int::model::EntityKind::Organization,
            "Conflict Keep LLC",
            os_int::model::Provenance::Analyst,
            None,
        )
        .expect("org keep");
    let org_absorb = store
        .add_entity(
            investigation_id,
            os_int::model::EntityKind::Organization,
            "Conflict Absorb LLC",
            os_int::model::Provenance::Analyst,
            None,
        )
        .expect("org absorb");
    store
        .assert_property(
            investigation_id,
            os_int::model::NewPropertyAssertion::new(
                org_keep,
                "registrar",
                "Northwind",
                os_int::model::Provenance::Collected,
            )
            .with_admiralty(os_int::model::AdmiraltyRating::parse("A2").ok()),
        )
        .expect("keep registrar");
    store
        .assert_property(
            investigation_id,
            os_int::model::NewPropertyAssertion::new(
                org_absorb,
                "registrar",
                "Southwind",
                os_int::model::Provenance::Agent,
            )
            .with_admiralty(os_int::model::AdmiraltyRating::parse("C3").ok()),
        )
        .expect("absorb registrar");
    store
        .resolve_entities(
            investigation_id,
            &[org_keep, org_absorb],
            org_keep,
            "seed property conflict for studio",
            "analyst",
        )
        .expect("seed merge");

    let entities_before = store
        .load_investigation(investigation_id)
        .expect("load before")
        .entities
        .len();
    let merges_before = store
        .list_entity_merges(investigation_id)
        .expect("merges before")
        .len();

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

    let (status, studio) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/resolution/studio"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{studio}");
    assert_eq!(studio["kpis"]["never_auto_merge"], true);
    assert_eq!(studio["kpis"]["reversible_v17_ledger"], true);
    assert!(
        studio["kpis"]["candidate_pair_count"].as_u64().unwrap_or(0) >= 1,
        "{studio}"
    );
    assert!(
        studio["kpis"]["high_confidence_pair_count"]
            .as_u64()
            .unwrap_or(0)
            >= 1,
        "{studio}"
    );
    assert!(
        studio["kpis"]["property_conflict_count"]
            .as_u64()
            .unwrap_or(0)
            >= 1,
        "{studio}"
    );
    assert!(
        studio["kpis"]["active_merge_ledger_count"]
            .as_u64()
            .unwrap_or(0)
            >= 1,
        "{studio}"
    );

    let candidates = studio["candidates"].as_array().expect("candidates");
    let jordan = candidates
        .iter()
        .find(|candidate| {
            let left_label = candidate["left"]["label"].as_str().unwrap_or("");
            let right_label = candidate["right"]["label"].as_str().unwrap_or("");
            left_label.contains("Jordan") || right_label.contains("Jordan")
        })
        .expect("jordan candidate");
    assert!(jordan["score"].as_f64().unwrap_or(0.0) >= 0.75, "{jordan}");
    assert!(jordan["breakdown"]["name_similarity"].as_f64().is_some());
    assert!(jordan["breakdown"]["shared_identifiers"].is_array());
    assert_eq!(jordan["merge_preview"]["zero_writeback"], true);
    assert!(jordan["merge_preview"]["conflicting_fields"].is_array());

    let conflicts = studio["property_conflicts"]
        .as_array()
        .expect("property conflicts");
    let registrar = conflicts
        .iter()
        .find(|row| row["key"] == "registrar")
        .expect("registrar conflict");
    let badges: Vec<&str> = registrar["assertions"]
        .as_array()
        .expect("assertions")
        .iter()
        .filter_map(|item| item["provenance_badge"].as_str())
        .collect();
    assert!(badges.contains(&"COL"), "{registrar}");
    assert!(badges.contains(&"AI"), "{registrar}");
    assert!(
        registrar["assertions"]
            .as_array()
            .expect("assertions")
            .iter()
            .any(|item| item["admiralty"] == "A2" || item["admiralty"] == "C3"),
        "{registrar}"
    );

    let (status, entities_after) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/entities"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{entities_after}");
    assert_eq!(
        entities_after["entities"]
            .as_array()
            .expect("entities")
            .len(),
        entities_before,
        "studio GET must not write entities"
    );
    let (status, merges_after) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/merges"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{merges_after}");
    assert_eq!(
        merges_after["merges"].as_array().expect("merges").len(),
        merges_before,
        "studio GET must not write the merge ledger"
    );

    let (status, suggestions) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/resolutions/suggestions"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{suggestions}");
    assert!(suggestions["suggestions"].as_array().is_some());

    for path in [
        format!("/v1/investigations/{case}/resolution/studio?min_score=1.5"),
        format!("/v1/investigations/{case}/resolution/studio?min_score=-0.2"),
        format!("/v1/investigations/{case}/resolution/studio?entity_kind=spaceship"),
        format!("/v1/investigations/{case}/resolution/studio?max_marking=purple"),
    ] {
        let (status, body) = get_json(&client, &base, token, &path).await;
        assert_eq!(status, reqwest::StatusCode::BAD_REQUEST, "{path} {body}");
    }

    let (status, missing) = get_json(
        &client,
        &base,
        token,
        "/v1/investigations/00000000-0000-0000-0000-000000000099/resolution/studio",
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::NOT_FOUND, "{missing}");

    let (status, redacted) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/resolution/studio?max_marking=tlp:green"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{redacted}");
    let redacted_text = redacted.to_string();
    assert!(
        !redacted_text.contains("Vault Alias") && !redacted_text.contains("Alias, Vault"),
        "TLP redaction leaked hidden entity: {redacted_text}"
    );
    assert!(
        !redacted_text.contains("Alex Rivera"),
        "TLP redaction leaked amber showcase person: {redacted_text}"
    );

    let (status, rejected) = post_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/resolutions/reject"),
        serde_json::json!({
            "entity_a": left.to_string(),
            "entity_b": right.to_string(),
            "reason": "analyst confirmed distinct operators"
        }),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{rejected}");

    let (status, after_reject) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case}/resolution/studio"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{after_reject}");
    let remaining = after_reject["candidates"].as_array().expect("candidates");
    let left_id = left.to_string();
    let right_id = right.to_string();
    assert!(
        remaining.iter().all(|candidate| {
            let candidate_left = candidate["left"]["id"].as_str().unwrap_or("");
            let candidate_right = candidate["right"]["id"].as_str().unwrap_or("");
            let pair = [candidate_left, candidate_right];
            !(pair.contains(&left_id.as_str()) && pair.contains(&right_id.as_str()))
        }),
        "{after_reject}"
    );
    assert!(
        after_reject["rejections"]
            .as_array()
            .expect("rejections")
            .iter()
            .any(|row| row["reason"] == "analyst confirmed distinct operators"),
        "{after_reject}"
    );
}

#[tokio::test]
async fn gotham_showcase_case_archive_studio() {
    let directory = tempfile::tempdir().expect("tempdir");
    let token = "gotham-case-archive-token";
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

    let (status, studio) = get_json(&client, &base, token, "/v1/cases/studio").await;
    assert_eq!(status, reqwest::StatusCode::OK, "{studio}");
    assert_eq!(studio["doctor"]["schema_version"], 17);
    assert_eq!(studio["doctor"]["archive_format_version"], 5);
    assert_eq!(studio["doctor"]["safety"]["passive_only"], true);
    assert_eq!(studio["doctor"]["safety"]["offline_local_first"], true);
    assert_eq!(studio["doctor"]["safety"]["no_silent_ai_writeback"], true);
    assert_eq!(studio["doctor"]["safety"]["never_auto_merge"], true);
    assert_eq!(studio["doctor"]["all_chains_valid"], true);
    assert!(studio["kpis"]["total_cases"].as_u64().unwrap_or(0) >= 1);
    let cases = studio["cases"].as_array().expect("cases");
    assert!(
        cases
            .iter()
            .any(|row| row["name"] == "Gotham Showcase" && row["audit_chain_status"] == "valid")
    );

    let (status, bad_marking) =
        get_json(&client, &base, token, "/v1/cases/studio?max_marking=secret").await;
    assert_eq!(status, reqwest::StatusCode::BAD_REQUEST, "{bad_marking}");

    let (status, preview) = post_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case_id}/archive/preview"),
        serde_json::json!({ "max_marking": "tlp:clear" }),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{preview}");
    assert_eq!(preview["zero_writeback"], true);
    assert_eq!(preview["format_version"], 5);
    assert_eq!(preview["tlp_compliant"], true);
    let digest = preview["payload_sha256"].as_str().expect("digest");
    assert_eq!(digest.len(), 64);
    let (status, preview_again) = post_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case_id}/archive/preview"),
        serde_json::json!({ "max_marking": "tlp:clear" }),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{preview_again}");
    assert_eq!(preview_again["payload_sha256"], digest);
    let archive_json = preview["archive_json"].as_str().expect("archive json");
    assert!(archive_json.contains("\"format_version\": 5"));
    let included = preview["included"]["entities"].as_u64().unwrap_or(0);
    let redacted_findings = preview["redacted"]["findings"].as_u64().unwrap_or(0);
    let redacted_entities = preview["redacted"]["entities"].as_u64().unwrap_or(0);
    assert!(
        redacted_findings >= 1 || redacted_entities >= 1,
        "tlp:clear preview must redact above-ceiling records: {preview}"
    );
    assert!(
        !archive_json.contains("Possible shared operator across PoPs"),
        "tlp:clear archive must not leak the amber finding title"
    );
    assert!(
        !archive_json.contains("Alex Rivera"),
        "tlp:clear archive must not leak the amber person entity"
    );
    let (status, full_preview) = post_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case_id}/archive/preview"),
        serde_json::json!({}),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{full_preview}");
    let full_entities = full_preview["included"]["entities"].as_u64().unwrap_or(0);
    assert!(
        included <= full_entities,
        "tlp:clear ceiling must not expand the archive ({included} > {full_entities})"
    );
    let full_json = full_preview["archive_json"].as_str().expect("full archive");
    assert!(
        full_json.contains("Alex Rivera")
            && full_json.contains("Possible shared operator across PoPs"),
        "unredacted Format 5 export should retain amber records"
    );

    let (status, missing) = post_json(
        &client,
        &base,
        token,
        "/v1/investigations/00000000-0000-0000-0000-000000000099/archive/preview",
        serde_json::json!({}),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::NOT_FOUND, "{missing}");

    let (status, bad_preview_marking) = post_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case_id}/archive/preview"),
        serde_json::json!({ "max_marking": "secret" }),
    )
    .await;
    assert_eq!(
        status,
        reqwest::StatusCode::BAD_REQUEST,
        "{bad_preview_marking}"
    );

    let showcase_json =
        std::fs::read_to_string(showcase_archive_path()).expect("showcase archive json");
    let (status, dry_run) = post_json(
        &client,
        &base,
        token,
        "/v1/cases/archive/import/preview",
        serde_json::json!({
            "archive_json": showcase_json,
            "target_name": "Gotham Showcase Import"
        }),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{dry_run}");
    assert_eq!(dry_run["zero_writeback"], true);
    assert_eq!(dry_run["never_overwrites_existing"], true);
    assert_eq!(dry_run["source_format_version"], 5);
    assert_eq!(dry_run["proposed_name"], "Gotham Showcase Import");
    assert_eq!(dry_run["remaps_ids"], true);
    assert!(dry_run["counts"]["entities"].as_u64().unwrap_or(0) > 0);
    assert!(dry_run["provenance"]["collected"].as_u64().unwrap_or(0) > 0);

    let (status, studio_after_preview) = get_json(&client, &base, token, "/v1/cases/studio").await;
    assert_eq!(status, reqwest::StatusCode::OK, "{studio_after_preview}");
    assert_eq!(
        studio_after_preview["doctor"]["total_investigations"],
        studio["doctor"]["total_investigations"]
    );

    let (status, malformed) = post_json(
        &client,
        &base,
        token,
        "/v1/cases/archive/import/preview",
        serde_json::json!({ "archive_json": "{not-json" }),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::BAD_REQUEST, "{malformed}");

    let (status, unsupported) = post_json(
        &client,
        &base,
        token,
        "/v1/cases/archive/import/preview",
        serde_json::json!({
            "archive_json": "{\"format\":\"os-int-investigation\",\"format_version\":99,\"exported_at\":\"2026-01-01T00:00:00Z\",\"data\":{}}"
        }),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::BAD_REQUEST, "{unsupported}");

    let (status, unconfirmed) = post_json(
        &client,
        &base,
        token,
        "/v1/cases/archive/import/commit",
        serde_json::json!({
            "archive_json": showcase_json,
            "target_name": "Gotham Showcase Import",
            "confirm": false
        }),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::BAD_REQUEST, "{unconfirmed}");

    let (status, committed) = post_json(
        &client,
        &base,
        token,
        "/v1/cases/archive/import/commit",
        serde_json::json!({
            "archive_json": showcase_json,
            "target_name": "Gotham Showcase Import",
            "confirm": true
        }),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::CREATED, "{committed}");
    assert_eq!(committed["name"], "Gotham Showcase Import");
    assert_eq!(committed["never_overwrites_existing"], true);
    assert_eq!(committed["remapped_ids"], true);
    let imported_id = committed["investigation_id"]
        .as_str()
        .expect("imported id")
        .to_string();
    assert_ne!(imported_id, case_id);

    let (status, imported_case) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{imported_id}"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{imported_case}");

    let (status, audit) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{imported_id}/audit"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{audit}");
    assert!(
        audit["audit"]
            .as_array()
            .expect("audit")
            .iter()
            .any(|entry| entry["kind"] == "archive_import_commit"),
        "{audit}"
    );

    let (status, original) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case_id}"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{original}");
    assert_eq!(original["investigation"]["name"], "Gotham Showcase");

    let (status, original_entities) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{case_id}/entities"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{original_entities}");
    let (status, imported_entities) = get_json(
        &client,
        &base,
        token,
        &format!("/v1/investigations/{imported_id}/entities"),
    )
    .await;
    assert_eq!(status, reqwest::StatusCode::OK, "{imported_entities}");
    let original_provenance: Vec<String> = original_entities["entities"]
        .as_array()
        .expect("original entities")
        .iter()
        .map(|item| {
            format!(
                "{}:{}",
                item["value"].as_str().unwrap_or(""),
                item["provenance"].as_str().unwrap_or("")
            )
        })
        .collect();
    let imported_provenance: Vec<String> = imported_entities["entities"]
        .as_array()
        .expect("imported entities")
        .iter()
        .map(|item| {
            format!(
                "{}:{}",
                item["value"].as_str().unwrap_or(""),
                item["provenance"].as_str().unwrap_or("")
            )
        })
        .collect();
    assert_eq!(
        imported_provenance.len(),
        original_provenance.len(),
        "import must keep entity count"
    );
    for pair in &original_provenance {
        assert!(
            imported_provenance.contains(pair),
            "provenance must survive import for {pair}: {imported_entities}"
        );
    }
    assert!(
        imported_provenance
            .iter()
            .any(|pair| pair.ends_with(":agent") || pair.ends_with(":collected")),
        "imported case must retain COL/AI provenance labels: {imported_entities}"
    );
}
