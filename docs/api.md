# Ontology HTTP API

`os-int serve` and `os-int ui` expose a **localhost** ontology bus: read Object View / Search Around / suggestions, propose Actions, and accept **explicit** analyst writes (watches/alerts, schema, human-confirmed merge / not-same). Proposals stay pending until an analyst accepts them. The API never silently auto-merges identities or runs collectors. Both commands also serve the embedded SPA at `/` with a strict Content-Security-Policy (no external CDNs).

Bind defaults to **`127.0.0.1:8743`** for `serve` and **`127.0.0.1:8787`** for `ui`. Unauthorized requests to data routes return **401**.

## Start

```bash
os-int serve
os-int serve --bind 127.0.0.1:8743 --token "$OS_INT_API_TOKEN"
os-int ui --case "Example Corp" --no-open
# Non-loopback binds are refused unless you pass --allow-non-loopback.
```

Configuration (`config.toml`):

```toml
[api]
bind = "127.0.0.1:8743"
# Empty token: serve mints an ephemeral token and prints it once.
token = ""
```

`--token` and `OS_INT_API_TOKEN` override `[api].token`. Send `Authorization: Bearer <token>` or `X-Osint-Token: <token>`.

`GET /health` and `GET /openapi.json` do not require a token. Every `/v1/…` route does.

## Routes

| Method | Path | Purpose |
| --- | --- | --- |
| `GET` | `/health` | Liveness |
| `GET` | `/openapi.json` | OpenAPI 3.0.3 snippet |
| `GET` | `/v1/investigations` | List cases |
| `POST` | `/v1/investigations` | Create a case (`title`, optional `summary` / `marking`). Audited. **201** |
| `GET` | `/v1/pivot/lookup?value=…&kind=…&max_marking=…` | Cross-case entity lookup (normalized value; optional kind + marking ceiling). Empty value / bad kind / bad marking → **400** |
| `GET` | `/v1/pivot/overlaps?case_id=…&kind=…&min_cases=…&limit=…&max_marking=…` | Cross-case entity overlaps (`min_cases` default 2). Unknown `case_id` → **404**; `min_cases < 2` / bad kind / bad marking → **400** |
| `GET` | `/v1/pivot/matrix?ceiling=…&kind=…&min_cases=…` | Cross-case **bridge matrix**: sorted visible `cases`, upper-triangular `pairs` (`shared_count` + up to 5 `sample_keys`), and `bridges` (≥ `min_cases`, default 2) with per-case occurrences (`short_ref`, markings, provenance). Strict TLP isolation via `ceiling` (alias `max_marking`): above-ceiling investigations are omitted entirely; above-ceiling entities are redacted before overlap math. Invalid `ceiling` / `kind` / `min_cases < 2` → **400**. Deterministic ordering. No schema or archive bump. |
| `GET` | `/v1/search?q=…&kind=…&ceiling=…&limit=…` | Workspace-wide FTS5 search across all cases with strict TLP isolation. Empty/whitespace `q` → **200** `{ hits: [], total: 0 }`. Invalid `kind` / `ceiling` / `limit` (`0` or `>100`) → **400**. Default `limit` 25 (max 100). Above-ceiling cases and records never appear. |
| `GET` | `/v1/operations/overview?ceiling=…&recent_limit=…` | **Mission Control** multi-case operations portfolio: KPI strip, per-case operational summaries (entities/links/evidence/findings, pending proposals, open conflicts, watches, schema violations, active merges, audit-chain validity), custody-chain health, and newest-first recent audit activity. Strict TLP isolation via `ceiling` (`TLP:CLEAR`‥`TLP:RED`): above-ceiling cases are omitted entirely; visible cases are redacted before counts. Watch triggers use stored open/acknowledged alerts only (never probes). Invalid `ceiling` / `recent_limit` (`0` or `>100`) → **400**. Default `recent_limit` 25. Deterministic ordering. No schema or archive bump. |
| `GET` | `/v1/portfolio/matrix?max_marking=…&q=…&sort=…` | **Portfolio Operations Matrix**: store-wide case health, pairwise canonical-entity overlap + Jaccard, TLP distribution, SHA-256 audit-chain integrity, pending AI proposals, watchlist alerts, resolution candidates, and shared-entity hotspots (cap 25). Strict TLP isolation via `max_marking`: above-ceiling investigations are omitted entirely and counted only in `redacted_case_count` (names, IDs, and counts never leak); each visible case is redacted before counts and overlap math. `q` filters case names; `sort` is `risk` \| `entities` \| `alerts` \| `proposals` \| `name` (default `risk`). Invalid marking or sort → **400**. Pressure score = `alerts*5 + proposals*3 + resolution*2 + 25` if the audit chain is broken. No schema or archive bump. |
| `GET` | `/v1/cases/studio?max_marking=` | **Case Portfolio & Diagnostics Studio**: doctor (`schema_version` 17, Format 5, FTS5 health, per-case SHA-256 audit-chain status, locked `passive_only` / `offline_local_first` / `no_silent_ai_writeback` / `never_auto_merge`) plus deterministically sorted portfolio rows (counts, pending AI, watch alerts, V17 merge ledger). Optional `max_marking` omits above-ceiling cases from both `cases` and `doctor.chains` (IDs and names never appear) and redacts counts. `total_investigations` and `all_chains_valid` still cover the whole store so TLP filtering cannot hide tampering. Invalid marking → **400**. |
| `POST` | `/v1/investigations/{id}/archive/preview` | Read-only Format 5 export preview (`zero_writeback: true`). Body optional `max_marking`. Applies TLP redaction before serialization. Returns included vs redacted counts, provenance breakdown, SHA-256 digest, byte size, and `archive_json`. Unknown id → **404**; invalid marking → **400**. |
| `POST` | `/v1/cases/archive/import/preview` | Read-only archive import dry-run (`zero_writeback: true`, `never_overwrites_existing: true`). Body `archive_json`, optional `target_name`. Payload cap 2 MiB. Malformed JSON / oversized / unsupported format → **400**. |
| `POST` | `/v1/cases/archive/import/commit` | Confirmed import into a **brand-new** investigation. Requires `confirm: true`. Remaps ids when the source case already exists; never overwrites. Appends hash-chained `archive_import_commit` audit. **201**. `confirm != true` or invalid payload → **400**. |
| `GET` | `/v1/investigations/{id}` | One case |
| `GET` | `/ui/bootstrap` | SPA bootstrap (`token` when loopback-only bind; `null` otherwise). Rejects non-loopback `Host` and cross-site `Sec-Fetch-Site` with **403**. `Cache-Control: no-store` |
| `GET` | `/` | Embedded web UI (`text/html` + CSP) |
| `GET` | `/v1/investigations/{id}/entities` | Full entity records |
| `POST` | `/v1/investigations/{id}/entities` | Add entity (`kind`, `canonical_value`, optional `label` / `marking` / `provenance`). Authoring provenance is `analyst`/`external`/`analytical` only — never `collected` or `agent`. **201** |
| `GET` | `/v1/investigations/{id}/relationships` | Relationship records |
| `POST` | `/v1/investigations/{id}/relationships` | Link entities (`from_id`, `to_id`, `predicate`, optional `confidence` / `provenance`). **201** |
| `GET` | `/v1/investigations/{id}/sources` | Source records |
| `GET` | `/v1/investigations/{id}/findings` | Finding records |
| `POST` | `/v1/investigations/{id}/findings` | Record analyst finding (`title`, optional `body` / `provenance` / `marking` / `confidence`). **201** |
| `GET` | `/v1/investigations/{id}/events` | Event records |
| `GET` | `/v1/investigations/{id}/audit` | Append-only custody log |
| `GET` | `/v1/investigations/{id}/objects?kind=domain` | Visible entities |
| `GET` | `/v1/investigations/{id}/objects/{ref}` | **Object Explorer** panel (`E-1` or `P-1`): base Object View plus additive `property_assertions` (history + `has_conflict`), `conflicts`, entity-scoped `admiralty` / `corroboration`, `events`, and TLP-isolated `pivot` summary |
| `GET` | `/v1/investigations/{id}/entities/{entity_id}/assertions?include_history=false` | Property assertions (active, or full history) |
| `GET` | `/v1/investigations/{id}/entities/{entity_id}/conflicts` | Unresolved property conflicts (competing active values) |
| `GET` | `/v1/investigations/{id}/search-around?seed=E-1&hops=2&as_of=…&known_at=…` | Search Around (optional bi-temporal as-of) |
| `GET` | `/v1/investigations/{id}/search?q=example.com&kind=entity&limit=50&cursor=…` | Full-text search (FTS5) across entities, sources, findings, notes, events |
| `GET` | `/v1/investigations/{id}/graph/path?from=E-1&to=E-2&directed=false&max_hops=8&max_paths=3&as_of=…&max_marking=` | Shortest simple paths (optional TLP ceiling). Invalid `as_of` / `known_at` / `max_marking` → **400**; unknown entity or investigation → **404** |
| `GET` | `/v1/investigations/{id}/graph/common?left=E-1&right=E-2&as_of=…&max_marking=` | Common neighbors (Jaccard, Adamic–Adar; optional TLP ceiling) |
| `GET` | `/v1/investigations/{id}/graph/predict?entity_id=&min_common=&limit=&max_marking=&as_of=` | Deterministic missing-edge link prediction (Adamic–Adar / Jaccard / preferential attachment). Analytical lead only (`provenance: ANL`); response flags `analytical_lead_only` / `never_auto_link` / `never_writes_store`. Invalid `limit` / `min_common` / `max_marking` / timestamp → **400**; unknown entity or investigation → **404** |
| `GET` | `/v1/investigations/{id}/graph/components?as_of=…&max_marking=` | Weakly connected components (optional TLP ceiling) |
| `GET` | `/v1/investigations/{id}/graph/bridges?as_of=…&max_marking=` | Bridges and articulation points (optional TLP ceiling) |
| `GET` | `/v1/investigations/{id}/graph/centrality?top=&directed=&as_of=&known_at=&max_marking=` | PageRank, betweenness, k-core (optional marking ceiling) |
| `GET` | `/v1/investigations/{id}/graph/communities?min_size=&as_of=&known_at=&max_marking=` | Deterministic Label Propagation communities + modularity |
| `GET` | `/v1/investigations/{id}/graph/motifs?min_star_degree=&min_shared_pivots=&limit=&as_of=&known_at=&max_marking=` | Triangles / stars / shared-pivot bicliques. Out-of-range bounds → **400** |
| `GET` | `/v1/investigations/{id}/graph/cycles?directed=&undirected=&max_len=&limit=&as_of=&known_at=&max_marking=` | Bounded simple cycles (directed default). `max_len` outside 2..=8 or `limit` outside 1..=500 → **400** |
| `GET` | `/v1/investigations/{id}/graph/ego-diff?entity=&from=&to=&depth=&axis=&known_at=&max_marking=` | Bi-temporal ego-network diff. Invalid RFC3339, `from > to`, bad depth/axis → **400**; unknown entity → **404** |
| `GET` | `/v1/investigations/{id}/analytics/pattern-of-life?entity_id=&tz_offset_minutes=&bucket_secs=&z_threshold=&as_of=&max_marking=` | Cadence / quiet gaps / burst anomalies. `bucket_secs=0` or `> MAX_BUCKET_SECS` (~100y), bad `tz_offset_minutes`, or non-positive/NaN `z_threshold` → **400** |
| `GET` | `/v1/investigations/{id}/analytics/co-occurrence?window_secs=&min_count=&limit=&as_of=&max_marking=` | Temporal co-occurrence pairs (analytical lead only; never auto-links). `window_secs=0` or `> MAX_WINDOW_SECS` (~100y) → **400** |
| `GET` | `/v1/investigations/{id}/graph/diff?from=…&to=…&axis=valid\|known&known_at=…` | Bi-temporal as-of graph diff (`added_*` / `removed_*` / unchanged counts + `from_snapshot` / `to_snapshot`). Invalid RFC3339 or axis → **400**; unknown case → **404** |
| `GET` | `/v1/investigations/{id}/graph/as-of?valid_at=…&known_at=…` | Bi-temporal as-of graph snapshot (sorted entities + relationships). `as_of` is an alias for `valid_at`. Invalid/missing timestamp → **400**; unknown case → **404** |
| `GET` | `/v1/investigations/{id}/graph/workbench?max_marking=&as_of=&axis=valid\|recorded&seed=&hops=1..=3&entity_kinds=&predicates=&provenance=&path_from=&path_to=` | **Graph Canvas workbench** (`GraphWorkbenchView`): TLP-redacted, bi-temporal filtered nodes/edges plus precomputed `community_id`, normalized `centrality_score`, `is_articulation_point`, `is_bridge`, optional shortest-path highlight, COL/EXT/ANL/AI provenance counts, and counts-only redaction. Always `passive_only: true` and `zero_writeback: true`. `hops` without `seed` → **400**; hops outside 1..=3 → **400**; unpaired `path_from`/`path_to` → **400**. Existing `/graph*` routes stay backward-compatible |
| `GET` | `/v1/investigations/{id}/diff?from=…&to=…` or `?base_source=…&head_source=…` or `?collector=dns&latest=true` (+ optional `max_marking`) | Passive collector snapshot delta (`SnapshotDelta`). Invalid mode mix → **400**; unknown case/source → **404** |
| `GET` | `/v1/investigations/{id}/geo` | Geospatial intelligence view (`GeoView`: points, relationship arcs with Haversine `distance_km`, bounds). Reads `lat`/`lon`, `latitude`/`longitude`, `geo_lat`/`geo_lon`, or `coordinates`/`coords`/`geo`/`latlon` strings. Absorbed entities excluded. Unknown case → **404** |
| `GET` | `/v1/investigations/{id}/geo/studio?max_marking=&as_of=&known_at=&radius_km=` | **Geo Map Studio** — TLP-redacted mapped points, deterministic haversine co-location clusters, relationship arcs, and country / ASN / CIDR rollups plus a GeoJSON FeatureCollection. Default `radius_km=50` (finite, inclusive `[1, 2000]`). Applies `as_of` / `known_at` then `max_marking` before assembly, and rewrites assertion-backed `lat`/`lon`/`country`/`asn`/`prefix` fields from the as-of snapshot so later coordinates cannot leak. Invalid radius / marking / timestamp → **400**; unknown or cross-investigation id → **404**. Existing `/geo` stays backward-compatible |
| `GET` | `/v1/investigations/{id}/snapshots?collector=…&target=…` (+ optional `max_marking`) | Passive collector run ledger (`CollectorSnapshot[]`: id, collector, target, collected_at, content_hash, provenance, summary counts, status). `max_marking` redacts before listing. Empty when none match. Unknown case → **404** |
| `GET` | `/v1/blueprints/studio?investigation_id=&max_marking=&marking_ceiling=` | **Investigation Blueprints Studio** — four curated passive OSINT templates (`infrastructure-attribution`, `corporate-beneficial-ownership`, `disinformation-network`, `threat-actor-tracking`) with locked `passive_only` / `no_active_collectors` / `no_ai_writeback`. Optional `investigation_id` annotates every schema, watchlist, saved-view, and ACH item as `new` vs `already_present` after TLP ceiling filtering. Unknown or above-ceiling case → **404**; invalid marking → **400**. Read-only; Schema V17 / Format 5 unchanged |
| `POST` | `/v1/investigations/{id}/blueprints/apply` | Dry-run or idempotent blueprint apply. Payload cap 32 KiB. `dry_run` defaults **true** (zero writes, zero audit). `dry_run: false` creates only missing items and appends hash-chained `blueprint_apply`. Optional `include_schemas` / `include_watchlists` / `include_views` / `include_hypotheses` (default true), `marking`, `actor`, `reason`. Unknown blueprint → **404**; invalid marking or oversized payload → **400**. Hypotheses are analyst-seeded (`ANL`), never `COL` or `AI` |
| `GET` | `/v1/collectors/studio?investigation_id=&max_marking=&kind=&q=` | **Passive Collector & Sidecar Registry Studio** — locked safety posture, KPI ribbon, deterministically sorted built-in + configured sidecar rows (`COL` provenance, `passive` / `active_refused`), and an entity-kind compatibility matrix. Optional `investigation_id` attaches TLP-redacted snapshot counts; `max_marking` never leaks above-ceiling snapshot details. Unknown `kind` / `max_marking` → **400**; unknown case → **404**. Read-only; no schema or archive bump |
| `POST` | `/v1/collectors/validate-manifest` | Dry-run sidecar / custom-tool manifest validation (`{ format: "toml"\|"json", manifest_text }`). Payload cap 64 KiB. Always `zero_execution: true` and `zero_writeback: true`. Active tools, shell programs, and shell syntax are refused. Oversized payload → **400** |
| `GET` | `/v1/playbooks` | **Passive Playbook catalog** — bundled (+ configured custom) playbooks with step metadata (`mode: passive`, expected provenance `COL`/`EXT`, required inputs, network flag, safety). Always `passive_only: true`. Active tools/sidecars are flagged `blocked_reason` / `executable: false` and never run |
| `GET` | `/v1/investigations/{id}/playbooks` | Same catalog scoped to a case (unknown case → **404**) |
| `POST` | `/v1/investigations/{id}/playbooks/{playbook_id}/plan` | **Dry-run planner** (pure; zero writeback; no network). Body: optional `entity_ids`, `max_marking`, `as_of`, `known_at`. Returns per-step matched/skipped entities, expected provenance, `passive_safety`, `estimated_step_count`. Active tool → **400**; unknown playbook/case → **404** |
| `POST` | `/v1/investigations/{id}/playbooks/{playbook_id}/run` | Passive run gate. `dry_run` defaults **true** and returns the plan (`executed: false`). `dry_run: false` is refused over HTTP (use CLI/TUI for live passive collection). Active steps → **400**. Never shells out |
| `GET` | `/v1/investigations/{id}/playbooks/runs` (+ optional `max_marking`) | Collection history: `playbook_runs` (newest-first) + `collector_snapshots`. Ceiling redacts before listing |
| `GET` | `/v1/investigations/{id}/snapshots/diff?from=<uuid>&to=<uuid>` or `?base_id=&head_id=` (+ optional `max_marking`) | Diff two snapshot Source UUIDs in the same case (reuses the pure delta engine). Alias: `/snapshots/delta`. Invalid UUID → **400**; cross-investigation / unknown ids → **404** |
| `GET` | `/v1/investigations/{id}/timeline?max_marking=&as_of=&known_at=&axis=recorded\|valid&tracks=&provenance=&entity_id=&from=&to=&limit=&order=desc\|asc` | **Unified Case Timeline** — multi-track forensics stream (`observation` / `assertion` / `relationship` / `snapshot` / `watch_trigger` / `audit`) with deterministic `track_counts` + histogram `buckets`. Applies `as_of`/`known_at` then `max_marking` redaction before assembly (never leaks higher-TLP rows). Default `axis=recorded`, `order=desc`, `limit=250` (cap 1000). Invalid axis/tracks/provenance/limit/`from>to` → **400**; unknown case or `entity_id` → **404** |
| `GET` | `/v1/investigations/{id}/hypotheses` | Competing hypotheses |
| `POST` | `/v1/investigations/{id}/hypotheses` | Create hypothesis (`title`, optional `statement` / `marking`); analyst provenance. **201** |
| `PATCH` | `/v1/investigations/{id}/hypotheses/{hid}` | Update hypothesis `status` (`open` / `supported` / `refuted` / `archived`) |
| `GET` | `/v1/investigations/{id}/hypotheses/matrix` | ACH matrix (ranked hypotheses + diagnostic evidence) |
| `GET` | `/v1/investigations/{id}/hypotheses/evidence` | Raw ACH evidence links (stance, weight, provenance, rationale) |
| `PUT` | `/v1/investigations/{id}/hypotheses/{hid}/evidence` | Score/upsert ACH cell (`evidence_kind`, `evidence_id`, `stance`, optional `weight` / `rationale`) |
| `DELETE` | `/v1/investigations/{id}/hypotheses/{hid}/evidence?evidence_kind=&evidence_id=` | Unlink ACH cell (clear to unscored) |
| `POST` | `/v1/investigations/{id}/oql` | Evaluate OQL (`query`, optional `as_of` / `known_at` / `max_marking`). **400** on parse/validation errors |
| `POST` | `/v1/investigations/{id}/query-builder/run` | **Visual Ontology Query Builder** — compile a `VisualQuerySpec` to canonical OQL and return TLP-redacted rows plus facet histograms (`by_kind`, `by_provenance`, `by_marking`, `by_confidence_band`, `top_predicates`). Applies `as_of` / `known_at` then `max_marking` **before** filtering or counting. Entity `confidence` is the maximum score of visible incident links (`High`/`Confirmed` ≥ 0.8); `min_confidence` drops unrated entities and links/findings below the threshold. Canonical OQL has no confidence predicate, so the live compiler still emits parseable OQL and the builder applies the numeric threshold after redaction. Payload **> 32 KiB**, invalid target/kinds/provenances/markings/`min_confidence`, or `known_at` without `as_of` → **400**. Case marking above the ceiling redacts `case_name` to `[redacted]`. Read-only; schema V17 / Format 5 unchanged |
| `GET` | `/v1/investigations/{id}/views` | List saved OQL views (includes pinned analytical lenses whose `description` starts with `os-int:graph-lens-v1:`) |
| `POST` | `/v1/investigations/{id}/views` | Create/update a saved view (`name`, `query`, optional `description` / `default_max_marking`). Graph/Triad **Pin Lens** stores a `GraphLensSnapshot` JSON envelope in `description` with OQL placeholder `degree >= 0` |
| `GET` | `/v1/investigations/{id}/entities/{entity_id}/dossier-360?marking_ceiling=&as_of=&known_at=` | **Entity Dossier 360** — TLP-redacted identity, property-assertion conflict ledger, 1-hop typed relationships, evidence feed, cross-case appearances, ACH hypotheses, watchlist alerts, V17 merge lineage, and notebook `[[entity:<id>]]` citation. Applies `as_of` / `known_at` then `marking_ceiling` (`max_marking` alias) **before** assembly. `known_at` without `as_of` → **400**. Missing, above-ceiling, or temporally invisible `entity_id` → **404** (never reveals hidden objects). Above-ceiling neighbors, evidence, and investigations are omitted entirely. Read-only; schema V17 / Format 5 unchanged |
| `POST` | `/v1/investigations/{id}/pathfinding/analyze` | **Graph Pathfinding, K-Shortest Paths & Flow Chokepoint Studio** — Yen K-shortest simple paths, chokepoints, exact `min_edge_cut` / `min_vertex_cut`, and `mandatory_cut_vertices` over the projected graph. Applies `as_of` / `known_at` then `marking_ceiling` (`max_marking` alias) **before** resolving endpoints or walking edges. Payload **> 32 KiB**, invalid `max_hops`/`max_paths`/`direction`/`weight_mode`, or `known_at` without `as_of` → **400**. Invalid UUID, missing, above-ceiling, or temporally invisible `source_entity_id` / `target_entity_id` → **404** (never reveals hidden objects). Never traverses edges touching above-ceiling or temporally invisible entities. `passive_only` / `zero_writeback` / `tlp_enforced`. Read-only; schema V17 / Format 5 unchanged |
| `POST` | `/v1/investigations/{id}/compare/entities` | **Entity Comparison & Side-by-Side Diff Matrix Studio** — compares 2–4 entities and returns side-by-side profiles, pairwise Jaccard / hop / composite similarity, aligned property diffs, shared neighbors, shared evidence, and direct links. Applies `as_of` / `known_at` then `marking_ceiling` (`max_marking` alias) **before** resolving entities or computing overlap. Payload **> 32 KiB**, `<2` / `>4` ids, duplicate canonical ids, or `known_at` without `as_of` → **400**. Invalid UUID, missing, above-ceiling, or temporally invisible `entity_id`, unknown investigation, or investigation marking above the ceiling → **404** (never reveals hidden objects). Never includes above-ceiling neighbors, links, assertions, or evidence in overlap metrics. `passive_only` / `zero_writeback` / `tlp_enforced`. Read-only; schema V17 / Format 5 unchanged |
| `GET` | `/v1/investigations/{id}/health/studio?as_of=&known_at=&stale_days=&severity=&category=&marking_ceiling=` | **Ontology Health, Quality & Coverage Diagnostics Studio** — TLP-redacted 0–100 scorecard, seven dimension sub-scores, coverage ratios, and deterministic findings with severity and remediation pivots. Applies `marking_ceiling` (`max_marking` alias) **before** bi-temporal filtering so hidden records never leak into scores, counts, or findings. `stale_days` default 90, allowed `1..=3650`. Out-of-range / non-integer `stale_days`, unknown `severity` / `category`, invalid RFC3339, or invalid marking → **400**. Unknown investigation or investigation marking above the ceiling → **404** (never reveals hidden objects). `passive_only` / `zero_writeback` / `tlp_enforced`. Read-only; schema V17 / Format 5 unchanged |
| `POST` | `/v1/investigations/{id}/triage/batch` | **Bulk Triage & Multi-Entity Batch Operations Studio** — dry-run (default) or audited apply of `set_marking` / `add_tags` / `remove_tags` / `set_confidence` / `append_analyst_note` / `add_to_watchlist` across `1..=100` distinct entity ids. Payload **> 32 KiB**, empty/`>100` ids, duplicate ids, invalid tags/confidence/note, `set_marking` above an explicit ceiling, or apply without a non-empty `reason` → **400**. Invalid UUID, missing, or above-ceiling `entity_id` → **404** `entity does not exist in this investigation`. Unknown investigation or investigation marking above the ceiling → **404** `investigation not found`. Dry-run writes nothing. Apply mutates only changed entities in one transaction, preserves `COL`/`EXT`/`ANL`/`AI` provenance, and appends one SHA-256 `bulk_triage` audit event. Schema V17 / Format 5 unchanged |
| `GET` | `/v1/investigations/{id}/temporal/replay?max_frames=&known_at=&from=&to=&kind=&min_confidence=&focus_entity_id=&marking_ceiling=` | **Temporal Replay & Graph Evolution Studio** — deterministic bi-temporal keyframes of the visible ontology graph with per-frame metrics, node/edge snapshots, and deltas (`added` / `removed` / property changes / new evidence). Applies `marking_ceiling` (`max_marking` alias) **before** extracting candidate timestamps so redacted records never leak into clocks, counts, or deltas. Optional `known_at` freezes epistemic time while `as_of` walks keyframes. `max_frames` default 24, allowed `2..=48`; out-of-range / non-integer `max_frames`, `from > to`, invalid RFC3339, or `min_confidence` outside `0.0..=1.0` → **400**. Invalid UUID, missing, or above-ceiling `focus_entity_id`, unknown investigation, or investigation marking above the ceiling → **404** (never reveals hidden objects). `passive_only` / `zero_writeback` / `tlp_enforced`. Read-only; schema V17 / Format 5 unchanged |
| `GET` | `/v1/investigations/{id}/lineage/studio?entity_id=&max_marking=&as_of=&known_at=` | **Data Lineage & Source Reliability Studio** — TLP-redacted 3-layer DAG (`Source/Collector -> Evidence -> Claims`), 6×6 NATO Admiralty matrix, source-concentration profiles, and Single-Source / AI-Only vulnerability triage. Applies `as_of` / `known_at` then `max_marking` **before** assembling nodes, edges, profiles, matrix cells, or risk rows. `known_at` without `as_of` → **400**. Missing or above-ceiling `entity_id` → **404** (never reveals hidden objects). Case marking above the ceiling redacts `case_name` to `[redacted]`. Read-only; schema V17 / Format 5 unchanged |
| `GET` | `/v1/investigations/{id}/views/studio` | Saved Views & Workspaces Studio: KPIs, TLP-safe live match counts, kind/`q` filters. Redacts **before** evaluation. Omits views whose `default_max_marking` exceeds `max_marking`. `passive_only` / `zero_writeback` / `tlp_enforced` |
| `GET` | `/v1/investigations/{id}/workbench/layouts?max_marking=&as_of=&known_at=` | **Split-pane workbench layouts**: deterministic analytical presets (`graph-explorer`, `graph-timeline`, `geo-pol`, `oql-graph`, `ach-evidence`, `triage-proposals`, `resolution-merges`) plus TLP-redacted `case_signals`. Applies `as_of`/`known_at` then `max_marking` **before** counting. Preset `reason` strings use aggregate counts only. Case marking above the ceiling redacts `case_name`. `known_at` without `as_of` → **400**; unknown case → **404**. Read-only; schema V17 / Format 5 unchanged |
| `GET` | `/v1/investigations/{id}/views/{name}/run` | Run a saved view (caller `max_marking` cannot widen past the view default) |
| `POST` | `/v1/investigations/{id}/views/{name}/preview` | Read-only live evaluation (`max_marking`, optional `as_of`) with provenance, Admiralty grades, and redaction counts. **404** if the view is withheld by TLP |
| `PATCH` | `/v1/investigations/{id}/views/{name}` | Update `name` / `description` / `query` / `default_max_marking` (UUID or name). Audits `saved_view_updated` |
| `DELETE` | `/v1/investigations/{id}/views/{name}` | Delete a saved view or pinned lens by name or UUID (**404** if missing). Existing clients may omit `confirm` |
| `GET` | `/v1/investigations/{id}/schema` | Per-case ontology schema page (`schema`, `configured`, optional `updated_at`). When none is set, returns an empty default schema with `configured: false` |
| `PUT` | `/v1/investigations/{id}/schema` | Validate and persist a schema JSON body; returns saved `schema` + live `conformance` summary (**400** on invalid definition) |
| `DELETE` | `/v1/investigations/{id}/schema` | Clear the schema (`{ "cleared": true\|false }`) |
| `GET` | `/v1/investigations/{id}/schema/validate?max_marking=…&as_of=…&known_at=…` | Raw conformance report against the stored schema (**400** if none configured / bad query) |
| `GET` | `/v1/investigations/{id}/schema/conformance?max_marking=…&as_of=…&known_at=…` | Schema Studio report (`total_checked`, `compliant_count`, `violation_count`, `conformance_pct`, `by_kind`, enriched `violations`). Empty 100% report when no schema is configured |
| `GET` | `/v1/investigations/{id}/watches` | List declarative passive watch rules |
| `POST` | `/v1/investigations/{id}/watches` | Create a watch rule (`name`, `severity`, `condition`, optional `enabled` / `max_marking`). Invalid OQL/bounds/empty name → **400** |
| `PATCH` | `/v1/investigations/{id}/watches/{rule_id}` | Update/toggle a watch rule (`name?`, `severity?`, `condition?`, `enabled?`, `max_marking?`). At least one field required; empty/`null`/`none`/`clear` marking clears the ceiling. Audits `watch_rule_updated`. Empty body → **400**; missing → **404** |
| `DELETE` | `/v1/investigations/{id}/watches/{rule_id}` | Delete a watch rule (**404** if missing) |
| `POST` | `/v1/investigations/{id}/watches/evaluate` | Evaluate enabled rules against stored ontology only (`rule_id?`, `auto_resolve?`). Never collectors/probes/shell. Deterministic fingerprint dedupe; alerts are analytical |
| `GET` | `/v1/investigations/{id}/alerts?status=open\|acknowledged\|dismissed\|resolved` | List alerts (optional status filter) |
| `POST` | `/v1/investigations/{id}/alerts/{alert_id}/triage` | Triage an alert (`status` = acknowledged\|dismissed\|resolved, optional `note`/rationale). Audits `alert_triaged`. Bad status → **400**; unknown alert → **404** |
| `GET` | `/v1/investigations/{id}/resolution/studio?max_marking=&min_score=&entity_kind=` | **Entity Resolution & Conflict Triage Studio**: KPI badges (`never_auto_merge`, `reversible_v17_ledger`), deterministically scored candidate pairs with scoring breakdown + read-only pre-merge impact preview, TLP-filtered not-same rejections, and property-conflict triage. Optional `min_score` in `[0.0, 1.0]` and `entity_kind`. Invalid filters → **400**; unknown case → **404**. Read-only; never auto-merges. Existing `/resolutions/*` and `/merges` routes stay backward-compatible |
| `GET` | `/v1/investigations/{id}/resolutions/suggestions` | Scored merge suggestions with `evidence` + pre-merge `conflicts` (never applied; `/resolutions/suggest` is an alias) |
| `POST` | `/v1/investigations/{id}/resolutions/merge` | **Human-confirmed** merge (`entity_ids`, `canonical_id`, optional `reason`). Audited; never auto-invoked. Also writes V17 `entity_merges` ledger rows. Bad set / unknown entity → **400**/**404**; reader → **403** |
| `GET` | `/v1/investigations/{id}/resolutions/merges` | Immutable merge ledger (newest first; enriched with `status`, survivor chip, `actor` / `created_at`). Alias of `GET …/merges` |
| `POST` | `/v1/investigations/{id}/resolutions/unmerge` | Safe unmerge (`merge_id`, optional `reason`). Restores assertions/writes; appends `entity_unmerged` audit. Already-unmerged / LIFO → **409**; bad UUID → **400** |
| `GET` | `/v1/investigations/{id}/merges` | Merge Ledger Studio list (same enriched views as `/resolutions/merges`) |
| `POST` | `/v1/investigations/{id}/merges` | Pairwise reversible merge (`survivor_id`, `absorbed_id`, **required** `reason`). Returns **201** `{ merge, survivor }`. Same-entity / blank reason → **400**; missing → **404** |
| `POST` | `/v1/investigations/{id}/merges/{merge_id}/unmerge` | Safe unmerge by path (`reason` required). Returns `{ merge, restored_entity }`. Already-unmerged → **409**; unknown merge → **404** |
| `POST` | `/v1/investigations/{id}/resolutions/reject` | Persist not-same (`entity_a`, `entity_b`, optional `reason`) so the pair never resurfaces. Idempotent either order |
| `POST` | `/v1/investigations/{id}/actions` | Propose Actions; **202** with `status: pending` |
| `GET` | `/v1/investigations/{id}/proposals` | List proposals |
| `GET` | `/v1/investigations/{id}/proposals/studio?max_marking=&status=&kind=&min_confidence=` | **AI Proposal & Analyst Review Queue Studio**: KPI strip, enriched cards with structured before/after diff preview, TLP-filtered evidence refs, and decided-proposal audit rows. Optional `status` (`pending`\|`approved`\|`rejected`\|`all`), `kind`, and `min_confidence` in `[0.0, 1.0]`. Above-ceiling proposals are withheld (counts only). Read-only; never writes SQLite. Invalid filters → **400**; unknown case → **404** |
| `POST` | `/v1/investigations/{id}/proposals/batch-decide` | Guarded batch approve/reject (`confirm: true`, `decision`: `approve`\|`reject`, `proposal_ids` max 100, optional `rationale`). Each id goes through the existing `decide_proposal` invariants and hash-chained audit. Returns per-id `succeeded` / `skipped` / `failed`. Unconfirmed, empty, or invalid → **400**; unknown case → **404** |
| `POST` | `/v1/investigations/{id}/proposals/{pid}/approve` | **Human-confirmed** approve & apply. Audited; AI never auto-applies. Job-backed Actions (`RUN_COLLECTOR` / `GENERATE_REPORT` / `RUN_PLAYBOOK`) → **400** |
| `POST` | `/v1/investigations/{id}/proposals/{pid}/reject` | Reject a pending proposal without applying it. Audited |
| `GET` | `/v1/investigations/{id}/audit/verify` | Verify the SHA-256 audit hash chain (`valid`, `entry_count`, `head_hash`, `first_broken_index`, `error`) |
| `GET` | `/v1/investigations/{id}/audit/studio?marking_ceiling=&event_kind=&actor=&q=&from=&to=&limit=` | **Audit Chain Explorer Studio** — live SHA-256 verification of the full original chain (`verified`, `total_events`, `verified_events`, `genesis_hash`, `tip_hash`, `first_broken_seq`, `failure_reason`), TLP-redacted newest-first ledger, and deterministic telemetry (`filtered_count`, actor/kind counts, sensitive-event count, daily `activity_buckets`). `marking_ceiling` (`max_marking` alias) replaces above-ceiling entity/evidence/link/hypothesis labels with `[REDACTED]` **before** `q` matching so search cannot oracle-probe hidden objects. Unknown or above-ceiling investigation → **404** (no existence leak). Invalid marking / `event_kind` / RFC3339 / `limit` (1..=1000, default 200) → **400**. `passive_only` / `zero_writeback` / `tlp_enforced`. Read-only; schema V17 / Format 5 unchanged |
| `GET` | `/v1/investigations/{id}/custody/audit?limit=` | **Custody hash-chain inspector**: `valid`, `entry_count`, `genesis_hash`, `head_hash`, optional `first_broken_index` / `failure_reason`, newest-first `entries` (`sequence_index`, `action`, `actor`, `timestamp`, `summary`, `prev_hash`, `entry_hash`). `limit` 1..=1000 (default 200). Invalid limit → **400** |
| `POST` | `/v1/investigations/{id}/custody/release/preview` | Dry-run TLP release impact (`ceiling`, `format`: `json`\|`stix`\|`graphml`\|`csv`\|`html`). Returns kept vs redacted counts; when the case marking exceeds the ceiling sets `case_exceeds_ceiling: true` with a `reason` (no redaction). Invalid ceiling/format → **400** |
| `POST` | `/v1/investigations/{id}/custody/release/export` | Generate a deterministic TLP-redacted release bundle (`ceiling`, `format`, **required** non-empty `reason`). Returns UTF-8 `payload`, `payload_sha256`, `byte_length`, `filename`, `content_type`, `redaction_summary`, kept/redacted counts, and `audit_entry_id`. Appends immutable `custody_release_export` audit. Case marking above ceiling → **403**; missing reason / bad format → **400**. Never returns signing keys |
| `POST` | `/v1/custody/verify` | Stateless Ed25519 verification of a `ReleaseAttestation` JSON (`attestation` + `public_key`) or raw `payload` + `signature_hex` + `public_key`. Body cap 2 MiB. Private key fields refused → **400**. Returns `valid`, `key_fingerprint`, `public_key`, `payload_sha256`, optional `reason` |
| `POST` | `/v1/investigations/{id}/dossier/preview` | **Executive Intelligence Briefing preview** (optional `ceiling`, `title`, `sections`, `focus_entity_ids`, `max_timeline_events`). Runs `redact_investigation` before every section when a ceiling is set. Returns structured `IntelligenceDossierView` (executive summary / key entities / ACH / Admiralty corroboration & conflicts / timeline / custody attestation). Case marking above ceiling → **403**; invalid ceiling/section/UUID → **400** |
| `POST` | `/v1/investigations/{id}/dossier/export` | Render `markdown` or `html` briefing (`format`, **required** non-empty `reason`, plus preview fields). Returns UTF-8 `payload`, `payload_sha256`, `byte_length`, `filename`, `content_type`, `audit_entry_id`. Appends immutable `dossier_export` audit. HTML is offline/print-ready with TLP banners, `@media print`, strict entity escaping, and zero external URLs. Case marking above ceiling → **403**; missing reason / bad format → **400** |
| `POST` | `/v1/investigations/{id}/notebook/preview` | **Investigator Notebook live citation preview**. Body: `title` (required, trimmed, max 200), optional `author` (max 120), `executive_summary` (max 16 KiB), `sections` (max 40), optional `max_marking` / `as_of` / `known_at`. Payload cap 128 KiB. Parses `[[entity:<uuid>]]` / `[[evidence:<uuid>]]` / `[[hypothesis:<uuid>]]` / `[[link:<uuid>]]`, filters by `as_of`/`known_at`, then resolves against unredacted and `redact_investigation` views. Resolved citations emit safe labels, provenance (`COL`/`EXT`/`ANL`/`AI`), marking, and optional Admiralty codes. Above-ceiling citations become `[REDACTED: exceeds <TLP> ceiling]` with **zero** leak of title/value/kind/content. Missing or out-of-window IDs become `[UNRESOLVED: <ref>]`. Returns `NotebookPreviewView` (`rendered_summary`, `rendered_sections`, `citations`, `citation_summary` including `ai_citation_warning`, `sha256_preview`). **Strictly read-only.** `known_at` without `as_of`, invalid ceiling/format, or oversized payload → **400** |
| `POST` | `/v1/investigations/{id}/notebook/export` | Same validation and citation resolution as preview. `format`: `markdown` (default), `html`, or `json`. Renders a deterministic payload, computes SHA-256 over the exact exported bytes, and appends hash-chained `notebook_export` audit (`format`, `effective_marking`, section/citation counts, SHA-256 — never raw body text). Returns `NotebookExportView` (`filename`, `mime_type`, `format`, `sha256`, `bytes`, `effective_marking`, `citation_summary`, `content`). HTML is self-contained with strict escaping of untrusted strings and zero external URLs. Invalid format / ceiling / payload → **400**. **201** |
| `GET` | `/v1/investigations/{id}/export?format=archive\|stix\|graphml\|csv_nodes\|csv_edges\|html&max_marking=…&as_of=…` | Archive JSON (Format 5, default) or interoperability body. Optional `max_marking` / `as_of`; invalid values → **400**. Content-Types: `application/json`, `application/stix+json;version=2.1`, `application/graphml+xml`, `text/csv; charset=utf-8`, `text/html; charset=utf-8` |
| `GET` | `/v1/investigations/{id}/report?max_marking=tlp-green` | Markdown report. Optional `max_marking` adds a Redaction Notice; invalid values → **400** |
| `POST` | `/v1/investigations/{id}/ingest/preview` | **Structured Evidence Ingest dry-run** (`format`: `csv`\|`json`\|`stix`, `payload`, `source_label`, optional `provenance` / `default_marking`). Read-only planner: classifies new vs existing entities, relationships, `row_errors`, `skipped_warnings`, and V15 `schema_warnings`. Provenance is **EXT/ANL only** (default `external`); `collected`/`agent` → **400**. Payload max 1 MiB; max 500 entities / 1000 relationships. Unknown case → **404** |
| `POST` | `/v1/investigations/{id}/ingest/commit` | Commit the same planner through `apply_batch` + immutable `ingest_commit` audit (`format`, `source_label`, entity/relationship counts). Refuses with **400** when `row_errors` is non-empty or nothing new remains. Returns `IngestCommitReport` (`created_entities`, `matched_existing_entities`, `created_relationships`, `source_id`, `entity_refs`). **201** |
| `GET` | `/v1/investigations/{id}/stix/preview` (alias `/stix/bundle`) | **STIX 2.1 Indicator Studio export preview**. Optional `max_marking` / `as_of` / `known_at` via `workspace_as_of_redacted` + the shared STIX exporter. Returns `bundle`, `summary` (`counts_by_type`, `total_objects`, `redacted_entities_omitted`, `max_marking_applied`, `tlp_compliant`), and `indicators` rows. Invalid ceiling/time → **400**; unknown case → **404** |
| `POST` | `/v1/investigations/{id}/stix/import/preview` | **Read-only STIX 2.1 import dry-run** (`bundle` or `payload`, optional `source_label` / `default_marking`). `zero_writeback: true`. Provenance locked to **EXT**; COL/AI → **400**. Flags `potential_duplicate` matches and never auto-merges. Lists skipped STIX types. Malformed JSON / non-2.1 / oversized payload → **400** |
| `POST` | `/v1/investigations/{id}/stix/import/commit` | Human-confirmed STIX import. Requires `confirm: true`. Creates new EXT entities/relationships and a STIX source; existing matches stay unmerged. Appends SHA-256 hash-chained `stix_import_commit` audit. **201** |

`{id}` is a name, UUID, or unique UUID prefix (same as the CLI).

POST body:

```json
{
  "actions": [
    { "action": "ADD_FINDING", "title": "Mail policy gap", "details": "…" }
  ]
}
```

Accepted Action names match the catalog (`ADD_FINDING`, `ADD_NOTE`, `CREATE_PAGE`, `LINK_ENTITY`, `RUN_COLLECTOR`, `GENERATE_REPORT`, `PROPOSE_RESOLVE`, `PROPOSE_UNRESOLVE`, `RUN_PLAYBOOK`, `ASSERT_FINDING_TEMPLATE`, `PROPOSE_HYPOTHESIS`). Nothing in that list is applied by the API.

A `reader` on a shared-data-dir case receives **403** on POST.

## Scriptable CLI (same helpers)

```bash
os-int oql 'kind = domain' --case CASE
os-int view save domains --query 'kind = domain' --case CASE
os-int view run domains --case CASE --json
os-int schema set CASE --file schema.json
os-int schema validate CASE --json --strict-exit
os-int pivot lookup example.com --kind domain --max-marking tlp:green --json
os-int pivot overlaps --case CASE --min-cases 2 --json
os-int objects CASE
os-int get CASE E-1
os-int entity assertions CASE E-1
os-int entity assertions CASE E-1 --history --json
os-int entity conflicts CASE E-1
os-int search-around CASE E-1 --hops 2 --as-of 2024-06-01T00:00:00Z
os-int graph path CASE E-1 E-2 --as-of 2024-06-01T00:00:00Z
os-int graph diff CASE --from 2024-01-01T00:00:00Z --to 2024-12-31T00:00:00Z --json
os-int diff CASE --collector dns --latest --json
os-int diff CASE --from 2024-01-01T00:00:00Z --to 2024-12-31T00:00:00Z --markdown
os-int diff CASE --base-source S-1 --head-source S-2 --max-marking tlp:green
os-int graph link CASE E-1 resolves_to E-2 --valid-from 2024-01-01T00:00:00Z --valid-to 2024-06-01T00:00:00Z
os-int search CASE "example.com" --kind entity --limit 20
os-int graph path CASE E-1 E-2
os-int graph common CASE E-1 E-2
os-int graph components CASE
os-int graph bridges CASE
os-int resolve suggest CASE
os-int resolve suggest CASE --json
os-int resolve propose CASE E-1 E-4 --reason "same host"
os-int resolve merge CASE E-1 E-4 --dry-run   # preview conflicts; no write
os-int resolve merge CASE E-1 E-4             # analyst action (also POST /resolutions/merge)
os-int resolve merges CASE                   # merge ledger (also GET /resolutions/merges)
os-int resolve unmerge CASE <merge-uuid>     # safe unmerge (also POST /resolutions/unmerge)
os-int resolve reject CASE E-1 E-4 --reason "not the same host"
os-int export CASE --format stix -o bundle.json
os-int export CASE --format graphml --max-marking tlp-green -o case.graphml
os-int export CASE --format csv -o ./case-csv
os-int export CASE --format html --as-of 2024-06-01T00:00:00Z -o briefing.html
```

`GET /v1/investigations/{id}/search` returns `{ query, match_query, hits, next_cursor }`. Each hit has `kind`, `item_id`, `seq`, `short_ref`, `title`, `snippet`, and `rank` (BM25; lower is better). The query string is sanitized before `MATCH` so domains, emails, IPs, quotes, and FTS operators never produce a syntax error. Empty queries return zero hits. Pagination is stable: pass `next_cursor` as `cursor` for the next page.

`resolve propose` stores a pending `PROPOSE_RESOLVE`. `resolve merge` is the same confirmation the workbench uses; `--dry-run` previews property conflicts without writing. `resolve suggest` includes structured `evidence` (canonical value, username↔profile, normalized name, shared identifier, shared neighbors) and pre-merge `conflicts`. Multi-signal pairs collapse to one suggestion. `entity conflicts` inspects competing active assertions left on a survivor after merge. `resolve reject` persists a not-same pair locally (suppresses later suggestions for every rule) and is not an HTTP write.

OpenAPI lives at [`src/api/openapi.json`](../src/api/openapi.json) and is served at `/openapi.json`.
