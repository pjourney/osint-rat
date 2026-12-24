# Architecture

How `os-int` is put together, and the decisions that shape it. Read this before making a structural change. Day-to-day use is documented in the [user guide](guide.md).

## Contents

- [Who this is for](#who-this-is-for)
- [Principles](#principles)
- [Layers](#layers)
- [Where to make a change](#where-to-make-a-change)
- [Data flow](#data-flow)
- [Storage layout](#storage-layout)
- [Agent integration](#agent-integration)
- [Decisions](#decisions)
- [Glossary](#glossary)

## Who this is for

Contributors. The document assumes you can read Rust and want to know which module owns a behavior before you edit it.

A useful order:

1. Skim [Principles](#principles) and [Where to make a change](#where-to-make-a-change).
2. Read the layer that matches your change.
3. If you are about to reverse something in [Decisions](#decisions), update this file in the same pull request.

## Principles

1. **os-int orchestrates information, tools, sources, and agents.** Built-in collectors cover the passive basics. Everything else plugs in through the external tool registry, an Evidence Batch sidecar (`[[collectors.external]]`), file ingest, or an agent CLI.
2. **Provenance is a first-class concept.** Every observation is tied to a `Source`. Findings, entities, and relationships reference sources. Every record carries a `Provenance` (`collected`, `external`, `analyst`, `agent`) so AI inference is never silently promoted to fact.
3. **The UI thread never blocks on I/O.** HTTP, DNS, TLS, subprocesses, agent calls, HTML parsing, and report rendering run as background jobs on Tokio and report back through a bounded channel. SQLite writes stay on the UI task because they are small, transactional, and sub-millisecond for typical investigations. See [Decisions](#decisions).
4. **Untrusted content is data.** Everything collected from the network, files, repositories, or tool output is sanitized before it is rendered, and fenced as untrusted evidence before it is shown to an agent.
5. **Observation, not attack.** Built-in collectors perform ordinary DNS queries, RDAP lookups, single HTTP(S) fetches of user-specified targets, TLS handshakes, a public certificate-transparency search, public repository inspection, public profile URL checks, and passive subdomain expansion. Diagnostics describe published records (mail policy, response headers, certificate validity, DNSSEC, and `security.txt`). Gaps become collected findings and are removed when a later collection shows the check is in a good state. Tools marked `active` are refused. When a later collection of the same record has a new content hash, storage writes an "observation changed" timeline event.

## Layers

```text
                ┌──────────────────────────────────────────────┐
  terminal ───▶ │ tui/      event loop, rendering, overlays     │
  browser  ───▶ │ ui/ + web/  embedded Gotham-grade SPA (Vite)  │
                ├──────────────────────────────────────────────┤
                │ app/      App state, Actions, update logic    │  ◀── testable without a terminal
                ├──────────────┬───────────────┬───────────────┤
                │ jobs/        │ agent/        │ report/        │
                │ collectors/  │ tools/        │ exchange/ingest│
                │ playbook/    │               │                │
                ├──────────────┴───────────────┴───────────────┤
                │ storage/  SQLite (rusqlite) + file store      │
                ├──────────────────────────────────────────────┤
                │ model/    plain domain types (no Ratatui)     │
                └──────────────────────────────────────────────┘
```

| Module | Responsibility |
| --- | --- |
| `model/` | Domain types: `Investigation`, `Page`, `Source`, `Finding`, `Entity`, `Relationship`, `Resolution`, `Note`, `Artifact`, `TimelineEvent`, `Event`, `Hypothesis`, `SavedView`, `OntologySchema`, `WatchRule`, `Alert`, `JobRecord`, `AgentRun`, `Proposal`, `Playbook`, `Marking`, `AuditEntry`, `Member`. AI Proposal Review Queue Studio views in `proposal_studio` (pure KPI / diff preview / TLP withhold; no SQLite). ACH scoring in `hypothesis` (pure `ach_matrix`). Typed Ontology Query Language in `oql` (pure lexer/parser/evaluator; no SQLite). Per-case ontology schema conformance in `schema` (pure; advisory/strict-links validation; no SQLite). Marking-ceiling release in `redaction` (pure; counts-only `RedactionManifest`). Ed25519 release attestation in `custody` (pure; offline verify; no SQLite). Custody & Release Studio views in `custody_studio` (pure; hash-chain inspector + release preview + signature verify; no SQLite). Executive Intelligence Briefing / Dossier Studio in `dossier` (pure; reuses ACH, Admiralty corroboration, centrality, redaction, schema conformance, audit-chain verify; Markdown/HTML renderers; no SQLite). Cross-case entity pivot in `pivot` (pure; marking-ceiling isolation; no SQLite). Passive collector snapshot delta-diffing in `delta` (pure; marking-ceiling isolation; no SQLite). Object/link/Action registries and Object View data in `ontology`. Search Around and graph visibility in `graph`. Shortest paths, common neighbors, components, bridges, centrality (PageRank / betweenness / k-core), and communities in `graph_intel` (pure; no SQLite). Deterministic missing-edge link prediction (Adamic–Adar / Jaccard / common neighbors / preferential attachment) in `link_predict` (pure; 2-hop enumeration; analytical `ANL` leads only; `never_auto_link` / `never_writes_store`; never writes relationships; no SQLite; no Format 5 bump). Structural motifs, bounded cycle detection, and bi-temporal ego-network diffs in `motifs` (pure; marking-ceiling isolation; analytical only; no SQLite; no Format 5 bump). Pattern-of-life cadence / quiet gaps / bursts and temporal co-occurrence ranking in `pattern_of_life` (pure; analytical leads only; no SQLite; no Format 5 bump). Declarative passive watchlists and deterministic alerting in `watch` (pure evaluation; never probes, never merges, never mutates collected facts; alerts are `Provenance::Analytical`). Resolution bags and suggestion rules in `resolution`. Resolution Studio views in `resolution_studio` (pure KPI / scoring breakdown / pre-merge preview / TLP withhold; no SQLite). Saved Views & Workspaces Studio views in `views_studio` (pure KPI / TLP-safe OQL evaluation / preview; no SQLite). Passive Collector & Sidecar Registry Studio views in `collector_studio` (pure KPI / compatibility matrix / TLP snapshot coverage; no SQLite). Overlay timeline, unified multi-track case timeline (`case_timeline`), shared-event/source co-occurrence, GeoJSON, Haversine arcs, and `GeoView` in `timeline` / `case_timeline` / `cooccur` / `geo`. Short references (`S-12`, `E-4`, `C-1`, `V-1`, `L-1`, `H-1`, …). No UI or storage code. |
| `storage/` | `Store` wraps a SQLite connection: migrations, CRUD, applying collector output transactionally, loading a full `Workspace`. Graph query (`Store::search_around`) runs the same hop expansion as `model::search_around` on a loaded snapshot. Case-wide FTS lives in `storage/search.rs` (`Store::search_case` over `search_index`). Per-property provenance lives in `storage/assertions.rs` (`property_assertions`; `entities.fields` is the projection). Merge/unresolve/safe-unmerge/reject lives in `storage/resolution.rs` (merge reparents assertions onto the survivor and inserts V17 `entity_merges` ledger rows). Playbook runs and automations (`playbook_runs`, `automations`) are local tables, not archived. `resolution_rejections` (V7) and `entity_merges` (V17) are also local. `V5` adds `events` / `event_entities`. `V6` adds `investigations.marking`, append-only `audit_log`, and `investigation_members`. `V7` adds `resolution_rejections`. `V8` adds FTS5 `search_index` (derived; not archived). `V9` adds `property_assertions`. `V10` adds per-investigation SHA-256 hash chaining on `audit_log` (`prev_hash` / `hash`) with update/delete immutability triggers. `V11` adds `hypotheses` / `hypothesis_evidence` with FTS triggers. `V12` adds bi-temporal validity windows. `V13` adds NATO Admiralty grades. `V14` adds `saved_views` (named OQL queries; also archived as Format-5 additive `data.saved_views`). `V15` adds `ontology_schemas` (per-case ontology schema JSON; archived as Format-5 additive `data.ontology_schema`). `V16` adds `watch_rules` / `alerts` (declarative passive watchlists; archived as Format-5 additive `data.watch_rules` / `data.alerts`). `V17` adds `entity_merges` (immutable pairwise merge ledger for transactional unmerge; not archived; Format 5 unchanged). |
| `files.rs` | Investigation directory layout and content-addressed snapshot storage. |
| `collectors/` | `Collector` trait plus built-ins: DNS, RDAP, HTTP, TLS, certificate transparency, IP intelligence, repository, file, email, username, subdomain, optional API wrappers, and `[[collectors.external]]` sidecars. `diagnose` turns observations into structured readings. Collectors return a `CollectionOutput` and never touch the database. |
| `ingest/` | STIX 2.1, MISP, CSV/JSON observables, and Evidence Batch parsing. Untrusted files are size-capped; malformed input is an error, not a panic. Timestamps and coordinates are parsed without panicking. |
| `model/ingest.rs` | Structured Evidence Ingestion planner for the Gotham Import Studio (`csv` / `json` / `stix`). Pure dry-run against `InvestigationData` (dedupe, row errors, schema warnings) plus `EvidenceBatch` construction for commit. Provenance locked to EXT/ANL. HTTP: `POST …/ingest/preview` and `POST …/ingest/commit` (audited `ingest_commit`). |
| `model/geo_studio.rs` | Geospatial & Infrastructure Map Studio. Pure mapped points, single-linkage haversine clusters, relationship arcs, country/ASN/CIDR rollups, and GeoJSON. HTTP: `GET …/geo/studio` (`max_marking` / `as_of` / `radius_km`). Existing `/geo` stays backward-compatible. No schema or Format 5 bump. |
| `model/stix_studio.rs` | STIX 2.1 Threat-Intel Interoperability & Indicator Studio. Pure export preview (reuses `export_stix_bundle_with_redaction` + marking-ceiling pipeline) and import dry-run/commit planning. Import provenance locked to EXT; duplicates flagged `potential_duplicate` and never auto-merged. HTTP: `GET …/stix/preview`, `POST …/stix/import/preview` (`zero_writeback`), `POST …/stix/import/commit` (audited `stix_import_commit`). |
| `model/proposal_studio.rs` | AI Proposal & Analyst Review Queue Studio. Pure KPI / structured diff preview / TLP withhold; no SQLite. HTTP: `GET …/proposals/studio` (read-only) and `POST …/proposals/batch-decide` (explicit confirm; reuses `decide_proposal`). |
| `geo/` | Optional local geo database (JSON records or MMDB). Lookups stay on disk. Missing files return `None`. |
| `playbook/` | YAML playbooks and watch-set automations. Parse without panicking. Gather (collect/tools) runs on a job thread; commit applies every batch in one SQLite transaction. Active tools, nested playbooks, and silent finding writes are refused. Studio catalog / investigation dry-run planner / collection history live in `playbook/studio.rs` (view DTOs in `model/playbook_studio.rs`); HTTP plans never write SQLite or probe the network. Collector registry assembly and sidecar-manifest dry-run live in `collectors/studio.rs`. |
| `tools/` | External tool registry: `PATH` detection, built-in and user-defined tool definitions, argument templates. |
| `exec/` | The single place where subprocesses are spawned: no shell, explicit argv, timeouts, bounded output, process-group kill, cancellation, argument redaction for display and logs. |
| `agent/` | Agent profiles (Claude Code, Codex, generic), `AgentContext` and its prompt serialization, the streaming runner and output parsers, structured action proposals. |
| `jobs/` | `JobManager`: spawns tasks with cancellation tokens, a concurrency limit, and a bounded event channel. |
| `report/` | Markdown and JSON report generation. Renderers implement a small trait so HTML or PDF can be added later. |
| `export/` | Interoperability serializers (STIX 2.1, GraphML, CSV graph, offline HTML dossier). Shared pre-export pipeline: optional `as_of`, marking-ceiling redaction, absorbed-entity exclusion, deterministic ordering, centrality/community enrichment. Pure; no SQLite. |
| `exchange/` | Versioned, path-independent import and export of investigations. |
| `demo/` | Bundled Example Corp investigation snapshot (`examples/demo-case/`). |
| `gotham_showcase/` | Full-spectrum Gotham UI showcase archive (`examples/gotham-showcase/`) — geo, link prediction, ACH, snapshots, watches, pending proposals. Additive; does not replace `demo-case`. |
| `app/` | `App` owns config, store, workspace, job manager, and all UI state (including `GraphState`, `TimelineState`, `WorkbenchIntel` in `app/intel.rs`, and Review items in `app/review.rs`). Keys map to `Action`s through the command registry in `app/commands.rs`; `App::dispatch` performs state transitions and side effects. Table `/` grammar and sort keys live in `app/filter.rs`. The Rail is six destinations (Case, Entities, Evidence, Graph, Review, Jobs). Analytical cut views (`View::Ach`, `View::Intel`) and overlays (`Overlay::Oql`, `Overlay::Pivot`) stay off the Rail. Heavy ACH / centrality / pattern-of-life work is cached per investigation revision so redraws stay cheap. Per-investigation `ui_state` restores the last view, page, and agent thread after restart. Long notes open `$EDITOR` / `$VISUAL` without a shell. Errors persist in `last_error` until `x`. |
| `tui/` | Terminal setup and restore, the async event loop, cockpit themes (roles in `theme.rs` only), glyphs, keymap, width-aware tables (`table.rs`), empty/loading/error widgets, screens (`intel_screens.rs` for ACH / graph intelligence), overlays (including the OQL bar and cross-case pivot panel), and the motion engine (`motion.rs`). Rendering is a pure function of `App` plus the current animation frame. The workspace is Rail \| Board \| Inspector (Inspector is a bottom drawer below 110 columns; minimum 80×24). `--plain` stacks those panes linearly for screen readers. Inspector Sources shows the provenance glyph and source chain for the selected object; History is a single object. `os-int theme preview` lives here. Graph is an edge-labelled tree from the focused node; edges use corroboration heat (source count, never risk). There is no braille canvas. |
| `cli/` | Clap definitions and non-TUI commands (`list`, `new`, `open`, `export`, `import`, `collect`, `ingest`, `playbook`, `watch add\|list\|remove\|evaluate\|playbook`, `alerts list\|triage`, `report`, `geojson`, `cooccur`, `pivot`, `diff`, `marking`, `team`, `audit list`, `audit verify`, `release keygen\|sign\|verify`, `oql`, `view`, `schema`, `get`, `objects`, `search`, `search-around`, `graph`, `resolve`, `review`, `case`, `jobs`, `evidence`, `tools`, `serve`, `ui`, `bench`, `theme preview`, `doctor`, `config`). List commands accept `--json`. Writes that decide AI or merge (`review accept`, `resolve merge`) require `--yes` or an interactive `y`. `resolve reject` records a not-same pair without a confirm prompt. Glyphs follow the theme; colour is TTY-only; stdout that is not a TTY never animates. |
| `api/` | Localhost ontology HTTP API (`os-int serve` / `os-int ui`). Token auth. Read + Action propose + explicit analyst writes (case/entity/relationship/finding authoring, proposal approve/reject, `GET …/proposals/studio` and `POST …/proposals/batch-decide`, saved-view / schema / watch / alert / hypothesis-ACH, human-confirmed merge / not-same, `GET …/resolution/studio`). AI proposals never auto-apply. OpenAPI at `/openapi.json`. Graph intelligence under `/v1/investigations/{id}/graph/…` (paths, common, predict, components, bridges, centrality, communities, motifs, cycles, ego-diff, bi-temporal as-of snapshot `/graph/as-of`, bi-temporal graph diff `/graph/diff`, composed workbench `/graph/workbench`). Pattern-of-life / temporal co-occurrence under `/v1/investigations/{id}/analytics/…`. Snapshot delta under `/v1/investigations/{id}/diff` and `/v1/investigations/{id}/snapshots` (+ `/snapshots/diff` alias `/snapshots/delta`). Geospatial intelligence under `/v1/investigations/{id}/geo` (`GeoView`) and `/v1/investigations/{id}/geo/studio` (Geo Map Studio). OQL under `/v1/investigations/{id}/oql` and `/views`. Saved Views studio under `GET …/views/studio` and `POST …/views/{id}/preview`. Ontology schema under `/v1/investigations/{id}/schema`. Declarative watches and alerts under `/v1/investigations/{id}/watches` and `/alerts`. Competing hypotheses and ACH cell scoring under `/v1/investigations/{id}/hypotheses…`. Cross-case pivot under `/v1/pivot/…`. Workspace-wide TLP-isolated FTS under `GET /v1/search`. Mission Control portfolio under `GET /v1/operations/overview`. Collector & Sidecar Registry Studio under `GET /v1/collectors/studio` and `POST /v1/collectors/validate-manifest`. Case Portfolio, Archive Interop & Diagnostics Studio under `GET /v1/cases/studio`, `POST /v1/investigations/{id}/archive/preview`, and `POST /v1/cases/archive/import/preview|commit`. Serves the embedded SPA at `/` with strict CSP. |
| `ui/` | Embedded web UI assets (`web/dist` via `rust-embed`). Bootstrap token at `/ui/bootstrap` (loopback-only disclosure; Host / Sec-Fetch-Site gated). Placeholder HTML when `web/dist` is missing so Rust-only builds still compile. |
| `web/` | Vite + React + TypeScript SPA (Workspace Overview, **Mission Control** multi-case operations portfolio, Ontology Explorer, Graph / Map / **Case Timeline & Activity Forensics Studio**, synchronized Triad workspace with cross-pane selection · provenance · temporal brushing, **ACH Matrix & NATO Admiralty Corroboration Studio** / **Interactive OQL Studio** / Intel / Dossier / **Snapshot Delta-Diffing Studio**, Audit, Governance, Command Palette). The Graph Workbench ships a toggleable **Time Travel** strip (as-of scrubber + `T1→T2` as-of diff overlays via `/graph/as-of` and `/graph/diff`), **Pinned Lenses** (`lensState.ts` SavedView envelopes), **Presentation Export** (deterministic SVG / PNG / GraphML via `graphExport.ts`), and **Graph Canvas 2.0** (`GET …/graph/workbench`): Search Around toolbar, Force / Radial / Hierarchy / Community layouts, community / centrality / bridge / shortest-path overlays, mini-map, inspector drawer with guarded ANL link authoring, and JSON/CSV subgraph export. **OQL Studio** (`features/oql/`) is the Interactive OQL Query & Live Graph-Highlight surface: curated templates, field/operator chips, TLP ceiling + bi-temporal `as_of`, V14 SavedView CRUD (analyst views only; graph-lens envelopes stay in Graph), deterministic CSV/JSON export, and one-click Highlight / Inspect deep links into Graph Workbench — strictly passive over `/oql` + `/views`. Intel hosts the **Pattern-of-Life & Co-Occurrence Visual Studio** (`features/pol/`) — 7×24 cadence heatmap, z-score burst strip, temporal co-occurrence explorer — over existing `/analytics/…` engines, the **Link Prediction & Hypothesis Discovery Studio** (`features/predictions/`, **Link Discovery** tab) over `GET …/graph/predict` with Graph pair+neighbor highlighting and explicit ACH draft promotion (never auto-links), and the **Graph Structural Analytics Studio** (`features/analytics/`, **Network Analytics** tab) over `/graph/path|bridges|centrality|communities|motifs|cycles` with TLP ceiling, Key Players / Paths & Bridges / Communities & Motifs panels, and Highlight / Inspect deep links. The right-hand **Object Explorer** (`EntityInspector` + `lib/objectExplorer.ts`) is the Gotham Object Explorer 2.0 panel: tabbed Properties & History (assertion timelines + conflict badges), Connections & Leads (1-hop + on-demand `ANL` link prediction), and Evidence & Custody (findings, Admiralty grades, events, cross-case pivot). It reads the enriched `GET …/objects/{reference}` payload and never auto-writes links. Governance hosts the **Merge Ledger & Safe Unmerge Studio** (`features/merges/`) over V17 `entity_merges` — side-by-side compare, rationale-gated confirm, filterable ledger, and post-unmerge restore jumps; never auto-merges. The left rail **Resolution** destination (`g r`) hosts the **Entity Resolution & Conflict Triage Studio** (`features/resolution/`) — duplicate candidates with deterministic score breakdown and pre-merge impact preview, property-conflict triage, and the not-same registry over `GET …/resolution/studio`; merges require explicit confirm + rationale and never auto-apply. The left rail **AI Review** destination hosts the **AI Proposal & Analyst Review Queue Studio** (`features/proposals/`) — triage queue, side-by-side diff/evidence inspector, and decision audit log over `GET …/proposals/studio`; batch approve/reject requires explicit confirm + rationale and never silently writes. **STIX 2.1 Indicator Studio** (`features/stix/`, rail `g x`) inspects TLP-redacted export previews and dry-runs EXT imports without auto-merge. **Cases & Archives Studio** (`features/cases/`, rail `g f`) shows the portfolio doctor, TLP-redacted Format 5 export, and dry-run-then-confirm import into a new case. **Saved Views & Workspaces Studio** (`features/views/`, rail `g w`) lists V14 bookmarks and Graph Canvas lenses with TLP-safe live match counts, read-only preview, and confirmed create/edit. **Collector & Sidecar Registry Studio** (`features/collectors/`, rail `g n`) lists the passive catalog, compatibility matrix, locked safety posture, and dry-run sidecar manifests. Built in CI before `cargo test`. |
| `query/` | Scriptable list/get/search/search-around/graph/oql/resolve/pivot/diff helpers shared by the CLI and the API. Workspace-wide Mission Control rollups live in `operations_overview_view` (`model/operations.rs` view types + TLP ceiling isolation). |

## Where to make a change

| You want to… | Start here |
| --- | --- |
| Add a field to a record | `model/`, then a migration in `storage/migrations.rs`, then the row mapping in `storage/` |
| Add a passive collector | Implement `Collector`, register it in `CollectorRegistry::builtin`, and document it in [guide.md](guide.md#collectors) |
| Add a file ingest format | `src/ingest/`, CLI `os-int ingest`, palette **Ingest file** / FormKind::Ingest, [connectors.md](connectors.md) |
| Add or change a playbook | YAML under `playbooks/`, parser/executor in `src/playbook/`, palette **Run playbook** / `os-int playbook`, [playbooks.md](playbooks.md) |
| Change Passive Playbook & Collection Orchestration Studio | `model/playbook_studio.rs` (pure DTOs), `playbook/studio.rs` (catalog + dry-run planner + history), API `/v1/playbooks` + `/v1/investigations/{id}/playbooks…`, web `features/playbooks/`. Passive tools stay refused; HTTP run is dry-run only. No schema / archive bump. |
| Change Passive Collector & Sidecar Registry Studio | `model/collector_studio.rs` (pure DTOs / KPI / TLP snapshot coverage), `collectors/studio.rs` (built-in catalog + configured sidecars + manifest dry-run), `query.rs`, API `GET /v1/collectors/studio` and `POST /v1/collectors/validate-manifest`, web `features/collectors/` (rail **Collectors**, `g n`). Active tools and shell programs stay refused. Zero execution / zero writeback. No schema / archive bump. |
| Add an external sidecar | `[[collectors.external]]` emitting Evidence Batch JSON; example under `examples/connectors/` |
| Add a diagnostic reading | `collectors/diagnose.rs`. Record gaps with `record_findings` so a later good reading clears them |
| Add a built-in external tool | `tools/registry.rs` (`builtin_tools`). Keep `activity` passive |
| Change how processes are spawned | `exec/` only. Callers pass an argv. They do not build shell strings |
| Change what the agent is allowed to propose | `model/agent.rs` (`AgentAction`), the Action catalog in `model/ontology.rs`, and the instructions in `agent/context.rs`. `RUN_PLAYBOOK` may only name a bundled id |
| Change an object type, property schema, or link verb | `model/ontology.rs` and [ontology.md](ontology.md). Prefer a JSON property bag field over a new column |
| Change a key binding | `app/commands.rs` (the registry that drives the keymap, hint bar, palette, and generated help), then `tui/keymap.rs` for overlay/editing, and the keyboard tables in the user guide |
| Change a screen | `tui/screens.rs` (ACH / Intel boards in `tui/intel_screens.rs`). Put the state change in `app/` (analytical state in `app/intel.rs`), not in the widget. Object View is `View::Object`. Graph is `View::Graph`. ACH is `View::Ach`; graph intelligence is `View::Intel`. OQL and pivot are overlays. |
| Change a table column, sort, or `/` filter | `tui/table.rs` (headers, display-width truncation), `app/filter.rs` (grammar), then the board in `tui/screens.rs` |
| Change Search Around or graph caps | `model/graph.rs` (pure query), then `storage/graph.rs` (`Store::search_around`), then `app/graph.rs` and `tui/screens.rs` |
| Change shortest paths, common neighbors, components, bridges, centrality, or communities | `model/graph_intel.rs` (pure), then `query.rs`, CLI `os-int graph`, API `/v1/…/graph/…` (`?max_marking=` / `as_of` on path/common/components/bridges/centrality/communities), Graph Structural Analytics Studio (`web/src/features/analytics/`, IntelWorkbench **Network Analytics** tab), palette commands, [guide.md](guide.md#graph-and-search-around). No schema migration; archive Format 5 unchanged. |
| Change missing-edge link prediction | `model/link_predict.rs` (pure; Adamic–Adar / Jaccard / preferential attachment; 2-hop candidates; ANL analytical leads only — never auto-creates relationships; `never_writes_store`), then `query.rs`, CLI `os-int graph predict`, API `GET /v1/…/graph/predict` (`?max_marking=` / `as_of` / entity filter), Link Prediction & Hypothesis Discovery Studio (`web/src/features/predictions/`, IntelWorkbench **Link Discovery** tab; ACH draft promotion via explicit `POST …/hypotheses`), Graph Workbench Suggested Links overlay, [guide.md](guide.md#graph-and-search-around). No schema migration; archive Format 5 unchanged. |
| Change structural motifs, bounded cycle detection, or bi-temporal ego-network diffs | `model/motifs.rs` (pure; marking-ceiling isolation; no SQLite), then `query.rs`, CLI `os-int graph motifs\|cycles\|ego-diff`, API `/v1/…/graph/motifs\|cycles\|ego-diff`, [guide.md](guide.md#graph-and-search-around). No schema migration; archive Format 5 unchanged. |
| Change pattern-of-life cadence / quiet gaps / bursts or temporal co-occurrence analytics | `model/pattern_of_life.rs` (pure), then `query.rs`, CLI `os-int graph pattern-of-life` / `os-int graph co-occurrence`, API `/v1/…/analytics/…`, web PoL & Co-Occurrence Visual Studio (`web/src/features/pol/`, hosted by IntelWorkbench), [guide.md](guide.md#graph-and-search-around). Compose `snapshot_as_of` then `redact_investigation` before analysis. No schema migration; archive Format 5 unchanged. Co-occurrence is an analytical lead only — never an automatic link or identity merge. |
| Change bi-temporal validity / as-of Search Around / Graph Workbench time-travel | `model/temporal.rs` (pure `snapshot_as_of` / `diff_graph_as_of`), migration V12 in `storage/migrations.rs`, persist on relationships/assertions, CLI `--as-of` / `graph diff`, API `?as_of=` / `/graph/as-of` / `/graph/diff`, web Graph Workbench Time Travel strip (`web/src/features/graph/temporalDiff.ts` + `GraphWorkbench.tsx`). No schema or archive bump. |
| Change Graph Canvas workbench overlays / Search Around composition | `model/graph_workbench.rs` (pure; callers apply `as_of`/`axis` then `redact_investigation`), `query.rs` `graph_workbench_view`, API `GET /v1/…/graph/workbench`, web Graph Canvas 2.0 (`web/src/features/graph/`). Existing `/graph*` routes stay backward-compatible. No schema migration (stay on V17); archive Format 5 unchanged. |
| Change OQL or saved views | `model/oql.rs` (pure parser/evaluator), migration V14 in `storage/migrations.rs`, `storage/views.rs`, `query.rs`, CLI `os-int oql` / `os-int view`, API `/v1/…/oql` and `/v1/…/views`, [guide.md](guide.md) / [api.md](api.md). Compose `snapshot_as_of` then `redact_investigation` before evaluation. Archive Format 5 stays; `data.saved_views` is additive. |
| Change Saved Views, Analytical Workspaces & Investigation Bookmarks Studio | `model/views_studio.rs` (pure KPI / TLP-safe evaluation / preview; no SQLite), `query.rs` (`views_studio_view` / `views_studio_preview`), API `GET …/views/studio`, `POST …/views/{id}/preview`, `PATCH …/views/{id}`, web `features/views/` (rail **Saved Views**, `g w`). Existing `/views` list/create/run/delete stay backward-compatible. Stay on schema V17; archive Format 5 unchanged. |
| Change per-case ontology schemas or conformance validation | `model/schema.rs` (pure definition + validator), migration V15 in `storage/migrations.rs`, `storage/schema.rs`, CLI `os-int schema`, API `/v1/…/schema`, [guide.md](guide.md) / [api.md](api.md) / [schema.md](schema.md). Validation is an explicit audit; it never silently drops facts. Archive Format 5 stays; `data.ontology_schema` is additive. |
| Change declarative passive watchlists or alerts | `model/watch.rs` (pure evaluation; fingerprint dedupe; never probes/merges/mutates facts), migration V16 in `storage/migrations.rs`, `storage/watch.rs`, CLI `os-int watch` / `os-int alerts`, API `/v1/…/watches` (+ `PATCH …/watches/{rule_id}`) and `/v1/…/alerts/{id}/triage`, web Watch & Alert Triage Studio (`web/src/features/watches/`, Governance → Watchlists & Alerts; Mission Control watch badges deep-link here), [guide.md](guide.md) / [api.md](api.md). Alerts are always `Provenance::Analytical`. Archive Format 5 stays; `data.watch_rules` / `data.alerts` are additive. No schema bump for toggle/update. |
| Change Events, overlay timeline, or co-occurrence | `model/event.rs`, `model/timeline.rs`, `model/cooccur.rs`, `storage/events.rs`, then the Evidence/Graph time lens (`t`) / `os-int cooccur` |
| Change unified Case Timeline & Activity Forensics Studio | `model/case_timeline.rs` (pure multi-track assembly + histogram buckets; marking-ceiling isolation), `query.rs` (`case_timeline_view`), API `GET /v1/investigations/{id}/timeline`, web `features/timeline/` (`CaseTimelineStudio` + `timelineState.ts`; rail Timeline). Compose `workspace_as_of_redacted` before assembly. Triad still reuses client-side `buildTimeline` helpers. No schema migration; archive Format 5 unchanged. |
| Change markings, audit, or roles | `model/marking.rs`, `model/audit.rs`, `model/collaboration.rs`, `storage/audit.rs`, `storage/collaboration.rs`, then Case / palette **Open Audit** / `os-int marking` / `os-int team` / `os-int audit verify` / [collaboration.md](collaboration.md) |
| Change marking-ceiling export / report release | `model/redaction.rs` (pure), then `exchange.rs`, `report/`, CLI `--max-marking`, API `?max_marking=`, [ontology-exchange.md](ontology-exchange.md) / [guide.md](guide.md) / [api.md](api.md). No schema migration; archive `FORMAT_VERSION` stays 5 when only optional `redaction` is added. |
| Change Ed25519 release signing / offline custody verification | `model/custody.rs` (pure crypto + file-tree hashing; no SQLite), `AuditKind::ReleaseSigned` in `model/audit.rs`, `Store::record_release_signed` in `storage/audit.rs`, CLI `os-int release`, [guide.md](guide.md) / [SECURITY.md](../SECURITY.md). No schema migration; archive Format 5 unchanged. |
| Change Custody & Release Studio (hash-chain inspector, TLP release preview/export, HTTP verify) | `model/custody_studio.rs` (pure views), `query.rs` (`custody_*` / `build_custody_release_payload`), `AuditKind::CustodyReleaseExport` + `Store::record_custody_release_export`, API `/v1/investigations/{id}/custody/…` + `POST /v1/custody/verify`, web `features/custody/` in Governance Studio. Reuses `verify_audit_chain`, `redact_investigation`, `export/`, and `verify_attestation_crypto`. Never accepts private keys over HTTP. No schema migration; archive Format 5 unchanged. |
| Change Executive Intelligence Briefing / Dossier Studio | `model/dossier.rs` (pure compose + Markdown/HTML renderers), `query.rs` (`dossier_preview_view` / `build_dossier_export`), `AuditKind::DossierExport` + `Store::record_dossier_export`, API `POST …/dossier/preview` + `POST …/dossier/export`, web `features/briefing/`. Reuses `ach_matrix`, `analyze_corroboration`, `detect_property_conflicts`, `centrality_report`, `redact_investigation`, schema conformance, and `verify_audit_chain`. No schema migration; archive Format 5 unchanged. |
| Change ACH Matrix & NATO Admiralty Corroboration Studio | `model/hypothesis.rs` (`ach_matrix` pure Heuer ranking + diagnosticity) and `model/admiralty.rs` (`analyze_corroboration*`), API `GET …/hypotheses` (+ `/matrix` `/evidence`) and `GET …/corroboration` with `?max_marking=` redaction, web `features/ach/` (`AchCorroborationStudio` + `achState.ts`). Stance mutations remain explicit analyst PUTs (`ANL` provenance). No schema migration; archive Format 5 unchanged. |
| Change cross-case entity pivot / bridge matrix | `model/pivot.rs` (pure; marking-ceiling isolation; `cross_case_overlaps` / `pivot_lookup` / `cross_case_matrix`), then `query.rs`, CLI `os-int pivot`, API `/v1/pivot/lookup` `/overlaps` `/matrix`, web Pivot / Bridge Matrix workbench (`web/src/features/intel/`, `web/src/features/pivot/`), [guide.md](guide.md) / [api.md](api.md). No schema migration; archive Format 5 unchanged. |
| Change workspace-wide FTS / live Command Palette search | `storage/search.rs` (`Store::search_all_cases`), `query.rs` (`search_all_cases_view` + TLP isolation via `redact_investigation`), API `GET /v1/search`, `web/src/components/CommandPalette.tsx`. No schema migration; archive Format 5 unchanged. |
| Change Mission Control / multi-case operations portfolio | `model/operations.rs` (pure view types), `query.rs` (`operations_overview_view` + TLP ceiling isolation via `redact_investigation` + `verify_audit_chain`), API `GET /v1/operations/overview`, web Mission Control (`web/src/features/operations/`). Watch triggers use stored open/acknowledged alerts only (never probes). No schema migration; archive Format 5 unchanged. |
| Change passive collector snapshot delta-diffing | `model/delta.rs` (pure; marking-ceiling isolation; no SQLite), then `query.rs`, CLI `os-int diff`, API `/v1/investigations/{id}/diff` and `/v1/investigations/{id}/snapshots` (+ `/snapshots/diff` alias `/snapshots/delta`), web Snapshot Delta-Diffing Studio (`web/src/features/snapshots/`), [guide.md](guide.md) / [api.md](api.md). Prefer existing `source_id` / bi-temporal fields — no schema migration or archive bump unless genuinely required. |
| Change AI Proposal & Analyst Review Queue Studio | `model/proposal_studio.rs` (pure KPI + diff preview + TLP withhold; no SQLite), `query.rs` (`proposal_studio_view` / `batch_decide_proposals` via existing `decide_proposal`), API `GET …/proposals/studio` and `POST …/proposals/batch-decide`, web `features/proposals/` (`ProposalStudio` + `proposalState.ts`; rail **AI Review**). Zero silent writeback; AI never relabelled COL; merge proposals still require explicit review. No schema migration; archive Format 5 unchanged. |
| Change the HTTP API or scriptable get/search/search-around/resolve/pivot/diff | `src/api/`, `src/query.rs`, `os-int serve` / `os-int get` / `os-int search` / `os-int pivot` / `os-int diff`, [api.md](api.md) |
| Change the embedded web UI | `web/` (React SPA), `src/ui.rs` (asset serving + CSP), `os-int ui` / `os-int serve`, then rebuild `web/dist` before `cargo test` |
| Change the Object Explorer inspector (assertion history, Admiralty, pivot summary, predicted leads UI) | `src/model/object_explorer.rs` (pure grouping), `src/query.rs` (`object_explorer_view_for_ref`), `GET /v1/investigations/{id}/objects/{reference}`, `web/src/components/EntityInspector.tsx`, `web/src/lib/objectExplorer.ts`. No schema or archive bump; predictions stay on-demand via `/graph/predict`. |
| Change case-wide FTS (`search_index`) | `model/fts.rs` (safe query builder), `storage/search.rs`, migration V8 in `storage/migrations.rs`, then CLI/API/TUI search. Cross-case live search is `GET /v1/search` / `search_all_cases_view` (same index; TLP ceiling). |
| Change per-property assertions | `model/assertion.rs`, `storage/assertions.rs`, migration V9, archive format 5 in `exchange.rs`, then CLI `entity assertions` / API `/assertions` / TUI inspector badges |
| Change STIX export or the Object/Link mapping | `src/ingest/stix.rs`, `src/ingest/stix_export.rs`, `src/export/`, [connectors.md](connectors.md#stix-21) |
| Change STIX 2.1 Indicator Studio (preview, dry-run import, confirmed EXT commit) | `src/model/stix_studio.rs`, API `/v1/investigations/{id}/stix/…`, web `features/stix/`, [api.md](api.md) / [guide.md](guide.md). Reuses the STIX exporter and structured-ingest planner. No schema migration; archive Format 5 unchanged. |
| Change Case Portfolio, Archive Interop & Diagnostics Studio | `model/case_archive_studio.rs` (pure DTOs / provenance / TLP counts), `exchange.rs` (`parse_archive_json`, `import_archive_as_new_case`), `query.rs` (`case_studio_view` + export/import preview/commit), API `GET /v1/cases/studio`, `POST …/archive/preview`, `POST /v1/cases/archive/import/preview\|commit`, web `features/cases/` (rail **Cases & Archives**, `g f`). Import never overwrites; dry-run is `zero_writeback`; commit requires `confirm: true` and appends `archive_import_commit`. Export applies `max_marking` before serialization. Provenance COL/EXT/ANL/AI preserved. No schema migration; archive Format 5 unchanged. |
| Change GraphML / CSV graph / offline HTML dossier export | `src/export/` (shared pipeline + format modules), CLI `os-int export --format …`, API `?format=`, [guide.md](guide.md#reports-export-and-import) / [api.md](api.md) |
| Change incremental reload or scale benches | `model/workspace.rs` (`WorkspaceDelta`), `storage/delta.rs`, `storage/scale.rs`, [scale.md](scale.md) |
| Change the bundled demo case | `src/demo.rs` and `examples/demo-case/`; rewrite the JSON with the ignored test in `src/demo.rs` |
| Change the Gotham showcase fixture | `src/gotham_showcase.rs` and `examples/gotham-showcase/`; rewrite JSON with the ignored test in `src/gotham_showcase.rs`. Keep `examples/demo-case/` untouched. |
| Change embedded UI keyboard chords | `web/src/lib/shortcuts.ts`, `web/src/components/ShortcutHelpModal.tsx`, wire-up in `web/src/App.tsx` / `TopBar.tsx`; document in [guide.md](guide.md#embedded-ui-keyboard-chords) |
| Publish a community collector or playbook | [plugins.md](plugins.md), templates under `examples/community/` |
| Change release artifacts or the install one-liner | `.github/workflows/release.yml`, `scripts/install.sh`, [install.md](install.md) |
| Change geo fields, GeoJSON, or the offline geospatial map view | `model/geo.rs` (`GeoPoint`, `haversine_km`, `build_geo_view` → `GeoView`), `model/geo_studio.rs` (pure clusters / arcs / infrastructure rollups), `src/geo/`, IP/RDAP collectors, `os-int export --format geojson`, API `GET /v1/investigations/{id}/geo` and `GET /v1/investigations/{id}/geo/studio`, web Geo Map Studio (`web/src/features/geo/`). Read-only; no schema or archive bump. Compose `as_of` then marking-ceiling redaction before studio assembly. |
| Change the synchronized Triad workspace (Graph · Map · Timeline cross-brushing) | `web/src/features/triad/` (pure `triadState` + `TriadWorkspace`); reuses graph layout, geo projection/polygons, and timeline histogram modules. Session lenses stay in-memory; **pinned analytical lenses** reuse V14 Saved Views via a typed `os-int:graph-lens-v1:` description envelope (`web/src/features/graph/lensState.ts`) — no schema or archive bump. |
| Change Graph presentation export or analytical lens pinning | `web/src/features/graph/graphExport.ts` (deterministic SVG / GraphML / PNG helpers) + `lensState.ts` + toolbar popovers in `GraphWorkbench` / `TriadWorkspace`. Reuses existing `GET`/`POST`/`DELETE /v1/investigations/{id}/views`. Passive-only; strict XML escaping; no schema or archive bump. |
| Change merge, unresolve, safe unmerge, reject, suggestion rules, or property conflicts | `model/resolution.rs` (bags + multi-signal scoring + `MatchEvidence` + `EntityMergeRecord` ledger), `model/resolution_studio.rs` (pure studio view), `model/assertion.rs` (`detect_property_conflicts`), `storage/resolution.rs` / `storage/assertions.rs`, migration V17 `entity_merges`, then CLI `resolve merges\|unmerge` / API `/merges` (+ legacy `/resolutions/merges` `/resolutions/unmerge`) / `GET …/resolution/studio` / Resolution Studio (`web/src/features/resolution/`, rail `g r`) / Governance Merge Ledger & Safe Unmerge Studio (`web/src/features/merges/`). Zero schema / archive bump. Candidate pairs never auto-merge. |
| Add a palette command | `app/commands.rs` (`in_palette: true`), then handle the id in `App::run_command` |
| Change a colour or theme | `tui/theme.rs` only (`Color::` is forbidden elsewhere). Preview with `os-int theme preview` or palette `:theme` (`y` saves, Esc reverts). WCAG and colour-blind floors are tests in that file. Phosphor may enable an optional scanline (`ui.scanline`); it never encodes data. |
| Add or change an animation | `tui/motion.rs` (`CATALOGUE` plus a row in [UX_REVAMP_PLAN.md](UX_REVAMP_PLAN.md) §8.2). `ui.motion = full \| reduced \| off`. `--plain`, `OS_INT_PLAIN`, `NO_COLOR`, and `TERM=dumb` force off. |
| Add a report section | `report/`. Keep AI-written text labelled as inference |
| Change the on-disk export | `exchange/`. Follow the bump rules in [ontology-exchange.md](ontology-exchange.md#format_version-bump-rules). Bump `FORMAT_VERSION` if older archives would no longer import, or if a new collection must survive round-trip |

Collectors, tools, and the TUI do not write SQLite. `storage::apply` is the path that turns a `CollectionOutput` into rows.

## Data flow

```text
key press ──▶ keymap ──▶ Action ──▶ App::dispatch ──┬─▶ Store (sync, small writes)
                                                   └─▶ JobManager::spawn ──▶ Tokio task
                                                                                │
   draw ◀── App (dirty) ◀── App::handle_job_event ◀── bounded mpsc ◀────────────┘
```

- The event loop (`tui::run`) `select!`s over terminal events, job events, an optional 60 ms motion tick, and `SIGTERM` / `SIGHUP`. The motion interval is created when the first animation starts and dropped when the last one finishes: idle is zero timer wakeups. Ticks never write case data (the Review confirm bar has no timer path to accept). It redraws only when state is marked dirty, and animation ticks skip `terminal.draw` unless a region produced a new frame index.
- Collector output is applied in one SQLite transaction: sources are inserted, entities are upserted by `(kind, canonical value)`, relationships are upserted by `(from, kind, to)`, and every link records its supporting source.
- Opening a case still loads a full snapshot. Hot mutations (finding, note, page, marking, member, collector apply) merge a `WorkspaceDelta` into the in-memory `Workspace` so a 100k-object case does not rebuild every index. Resolution, playbooks, ingest, and reports still reload. See [scale.md](scale.md).

## Storage layout

```text
<data_dir>/                      platform data dir, or --data-dir
  os-int.sqlite3                 all structured data
  logs/os-int.log.YYYY-MM-DD     tracing output (never the TUI)
  cache/rdap/*.json              IANA RDAP bootstrap cache
  investigations/<uuid>/
    snapshots/ab/abcdef….bin     content-addressed raw HTTP bodies, RDAP JSON, …
    files/                       imported evidence files (content-addressed)
    agent/                       exact context packs sent to agents (audit trail)
    reports/                     generated reports
    repos/                       partial clones of public repositories
```

On Linux the platform data directory is `~/.local/share/os-int` and the config file is `~/.config/os-int/config.toml`. macOS and Windows use the `directories` crate paths documented in the [user guide](guide.md#where-files-live).

Database rows store **relative** paths inside the investigation directory, so an exported investigation can be imported on another machine unchanged.

## Agent integration

- An `AgentProfile` is configuration: program, argv template, adapter (output parser), how the prompt is delivered (`stdin`, argument, or file), working directory, and timeout. Profiles for Claude Code and Codex are built in. Any other CLI can be added in `config.toml` without recompiling.
- Placeholders (`{prompt}`, `{instructions}`, `{prompt_file}`, `{question}`, `{workdir}`) are substituted inside individual arguments. Arguments are never re-split and never pass through a shell.
- Claude Code runs as `claude -p --output-format stream-json --verbose --include-partial-messages --tools "" --no-session-persistence --system-prompt {instructions}` with the context pack on stdin. `--tools ""` disables every built-in tool, so prompt-injected content cannot make the agent run commands or read files.
- Codex runs as `codex exec --json --skip-git-repo-check --sandbox read-only --ephemeral`, with the prompt on stdin.
- The `AgentContext` is serialized to Markdown. Trusted os-int instructions are passed separately (system prompt) when the agent supports it. All collected material is wrapped in `<<<UNTRUSTED … nonce=…>>>` fences with a per-request random nonce, and any fence-like text inside the material is neutralized.
- The exact prompt is saved as an artifact for every run, so an analyst can audit what the agent saw.
- Agents may propose structured actions in a fenced `os-int-actions` JSON block: `ADD_FINDING`, `ADD_NOTE`, `CREATE_PAGE`, `LINK_ENTITY`, `RUN_COLLECTOR`, `GENERATE_REPORT`, `PROPOSE_RESOLVE`, `PROPOSE_UNRESOLVE`, `RUN_PLAYBOOK`, `ASSERT_FINDING_TEMPLATE`, `PROPOSE_HYPOTHESIS`. Proposals are stored as pending and applied only after the analyst accepts them. Accepted AI findings and hypotheses keep `provenance = agent`. Resolution never auto-merges. `RUN_PLAYBOOK` may only name a bundled playbook; nested playbooks are refused. Playbook-originated finding templates keep `analyst` provenance after accept.

## Decisions

| Decision | Rationale |
| --- | --- |
| `rusqlite` (bundled SQLite), synchronous, on the UI task | Simple, robust, portable. Writes are tiny. A storage actor can be introduced later without changing callers. |
| `hickory-resolver` for DNS instead of shelling out to `dig` | Works on every platform without external tools. `dig` remains available as an external tool. |
| RDAP via the IANA bootstrap registry (cached 7 days) | Queries the authoritative registry directly. |
| ASN data via Team Cymru's public DNS interface | Passive, free, no API key. |
| Manual redirect following | Records the full redirect chain and refuses redirects from public to private or loopback addresses. |
| Own text input widgets | Avoids locking the crate to a Ratatui version older than the one in use. `$EDITOR` is supported for long notes. |
| `aws-lc-rs` as the single rustls crypto provider | It is the default for the reqwest and rustls versions this crate uses. One provider avoids compiling two. |
| Short ids (`S-12`) are per-investigation sequence numbers. UUIDs are the primary keys | Humans and agents cite short ids. UUIDs keep import and export collision-free. |
| Incremental `WorkspaceDelta` after hot mutations; full reload when opening a case or after merge/playbook/ingest | Full reload stayed simple through Phase 7. Phase 8 patches hot paths so common actions stay under 50 ms at 100k objects. |
| Localhost HTTP API with a config token; Actions stay pending | Ontology as a bus for scripts and enterprise investigation platforms. AI / API never commits. Bind defaults to `127.0.0.1`. |
| Collectors return batches and do not touch SQLite | The CLI and the TUI share one apply path, and collectors stay testable without a database. |
| Evidence Batch sidecars instead of forking the crate | External connectors print versioned JSON on stdout; ingest parses it; apply stays in storage. |
| Subprocesses go through `exec/` | One place enforces "no shell", timeouts, output bounds, cancellation, and redaction. |
| Shared data dir + roles, not a sync server | SQLite WAL serializes writers. Last-write-wins with audit. Empty membership is single-user owner. |

## Glossary

| Term | Meaning |
| --- | --- |
| Investigation | One case. The unit of export, import, and the agent context pack. |
| Page | A subject inside a case. May carry a collector target. |
| Source | One observation, with provenance, a retrieval time, and usually a content hash. |
| Entity | A normalized identifier. Upserted by kind plus canonical value. Graph nodes are entities. |
| Search Around | Hop expansion from a seed entity along relationships, with optional kind / link / provenance / time filters and render caps. |
| Resolution bag | Canonical entity plus absorbed constituents. Property and source writes are recorded so unresolve can restore them. |
| Finding | A claim. Collected diagnostics, analyst conclusions, and accepted agent inferences are all findings, distinguished by provenance. |
| Review | The lane where AI, playbook, and merge proposals wait. `Shift+A` then `y` accepts. Enter never writes. |
| Proposal | A structured agent action waiting for the analyst to accept or reject it in Review. |
| Playbook | A YAML document of collect / Search Around / tool / template steps. Templates become pending proposals. |
| Automation | A watch set that re-runs collect steps and proposes Actions on changes. It does not silently write findings. |
| Marking | Traffic Light Protocol label on an investigation (or optionally an object). |
| Audit | Append-only governance log (`L-n`). Distinct from the investigative Timeline. |
| Role | `owner` / `analyst` / `reader` on an investigation when membership is listed. |
| Batch | The `EvidenceBatch` / `CollectionOutput` a collector returns. Applied in one transaction. |
| Short ref | `S-12` style id. Sequence number scoped to one investigation. |
| Activity | `passive` or `active`. Built-in collectors are passive. Tools marked `active` are refused. |

## See also

- [User guide](guide.md)
- [Examples](examples.md)
- [Database tables](schema.md)
- [Ontology](ontology.md)
- [Connectors](connectors.md)
- [Playbooks](playbooks.md)
- [Ontology Exchange Format](ontology-exchange.md)
- [Collaboration](collaboration.md)
- [HTTP API](api.md)
- [Scale](scale.md)
- [Install](install.md)
- [Plugins](plugins.md)
- [Success metrics](metrics.md)
- [Deferred work](deferred.md)
- [Vision](../VISION.md)
- [Phased roadmap](../PHASED_ROADMAP.md)
- [Contributing](../CONTRIBUTING.md)
- [Security policy](../SECURITY.md)
