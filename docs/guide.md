# Bastion user guide

This is the complete guide to using Bastion (formerly `os-int`): the workbench, the collectors, the agent, the command line, and the configuration file. The primary CLI binary is `bastion`; `os-int` remains a compatibility alias. For a shorter introduction, start with the [README](../README.md). **New users:** [install](install.md), then import [`examples/demo-case/`](../examples/demo-case/) and press `g` then `s`. For copy-paste sessions, see [examples](examples.md). For how the code is put together, see [ARCHITECTURE.md](ARCHITECTURE.md).

## Contents

- [Concepts](#concepts)
- [Where files live](#where-files-live)
- [The workbench](#the-workbench)
- [Building a case](#building-a-case)
- [Graph and Search Around](#graph-and-search-around)
- [Timeline and geospatial](#timeline-and-geospatial)
- [Entity resolution](#entity-resolution)
- [Markings, audit, and team](#markings-audit-and-team)
- [Collectors](#collectors)
- [Ingest](#ingest)
- [Playbooks](#playbooks)
- [Diagnostics](#diagnostics)
- [External tools](#external-tools)
- [Asking an agent](#asking-an-agent)
- [Reports, export, and import](#reports-export-and-import)
- [HTTP API and scriptable CLI](#http-api-and-scriptable-cli)
- [Command-line reference](#command-line-reference)
- [Configuration](#configuration)
- [Keyboard](#keyboard)
- [Troubleshooting](#troubleshooting)
- [Using it responsibly](#using-it-responsibly)

Install one-liners: [install.md](install.md). Plugin publishing: [plugins.md](plugins.md).

Worked sessions are in [examples](examples.md). Common questions are in the [FAQ](faq.md). The SQLite table map is in [schema](schema.md).

## Concepts

An **investigation** is one case. It has a name, an optional description, and everything collected or written for that case.

A **page** is one subject inside the case. Page types:

| Type | Typical target | Collectors can run |
| --- | --- | --- |
| Domain | `example.com` | yes |
| IP address | `192.0.2.15` | yes |
| URL | `https://example.com/about` | yes |
| Email | `alice@example.com` | yes |
| ASN | `AS13335` | yes |
| Repository | `https://github.com/owner/project` | yes, when `git` is installed |
| File | `/path/to/evidence.pdf` | yes |
| Username | `octocat` | yes |
| Person, Organization, Event, Generic | a name or a note | no |

Identifiers are normalized on the way in, so `Example.COM.` and `example.com` are the same entity.

A **source** is one observation: a DNS answer set, an HTTP response, an RDAP document, a tool's stdout. Sources keep a content hash. When a later collection of the same record hashes differently, Bastion writes an "observation changed" timeline event.

An **entity** is a normalized identifier (domain, IP, URL, email, ASN, repository, file, username, person, organization, certificate). A **relationship** is a directed link between two entities, such as `resolves_to` or `redirects_to`, optionally supported by sources.

A **finding** is a claim. It should cite the sources that support it. Confidence is `unknown`, `low`, `medium`, or `high`.

**Provenance** is stored on every record and shown as a glyph plus a short badge. Colour reinforces the glyph and never replaces it. `ui.ascii = true` uses the ASCII column.

| Provenance | Glyph | ASCII | Badge | Meaning |
| --- | --- | --- | --- | --- |
| `collected` | `●` | `C` | `COL` | Gathered by a collector or external tool |
| `external` | `◇` | `X` | `EXT` | Original material you supplied |
| `analyst` | `✎` | `A` | `ANL` | Written by you |
| `agent` | `◆` | `*` | `AI` | Inference from an agent. Stays labelled this way after you accept it |

**Short references** are how you cite records in notes, findings, agent questions, and reports:

| Prefix | Record | Prefix | Record |
| --- | --- | --- | --- |
| `P` | Page | `N` | Note |
| `S` | Source | `A` | Artifact |
| `F` | Finding | `T` | Timeline event |
| `E` | Entity | `J` | Job |
| `R` | Relationship | `Q` | Agent run |
| `V` | Resolution | `X` | Proposal |
| `C` | Event (instant or interval) | `L` | Audit |

`S-12` means "source number 12 in this investigation." The UUID remains the primary key.

Collectors record relationships with a small set of verbs. Any snake_case phrase is allowed when you link entities yourself. Ones you will see from built-in collectors include:

| Relationship | Typical meaning |
| --- | --- |
| `resolves_to` | A name resolved to an address |
| `alias_of` | Two names for the same subject, including `www` |
| `reverse_dns` | A pointer record for an address |
| `uses_nameserver` | A domain's nameserver |
| `mail_handled_by` | An MX target |
| `spf_includes` | A domain named by SPF |
| `redirects_to` | An HTTP redirect |
| `links_to` / `mentions` | A link or name found in a page |
| `presents_certificate` / `issued_by` / `covers` | A host's certificate, its issuer, and the names that certificate lists |
| `subdomain_of` | A discovered hostname beneath the name you collected |
| `announced_by` / `operated_by` | Origin ASN, network operator, or repository organization |
| `registered_with` / `registered_to` | RDAP registrar or registrant |
| `hosted_on` | An email address at a domain |
| `contributed_to` / `references` | A repository contributor, or a host a repository mentions |

## Where files live

Run `bastion config` to print the paths this process will use. Resolution order:

1. `--config` / `--data-dir` on the command line
2. `BASTION_CONFIG` / `BASTION_DATA_DIR`, then `OS_INT_CONFIG` / `OS_INT_DATA_DIR`
3. `storage.data_dir` in the config file (data directory only)
4. The platform default (`os-int` directories, unless a `bastion` directory already exists)

| Platform | Config file | Data directory |
| --- | --- | --- |
| Linux | `~/.config/os-int/config.toml` | `~/.local/share/os-int/` |
| macOS | `~/Library/Application Support/os-int/config.toml` | `~/Library/Application Support/os-int/` |
| Windows | `%APPDATA%\os-int\config.toml` | `%APPDATA%\os-int\` |

```text
<data_dir>/
  os-int.sqlite3                     structured records
  logs/os-int.log.YYYY-MM-DD         tracing output (never the TUI)
  cache/rdap/*.json                  IANA RDAP bootstrap cache
  investigations/<uuid>/
    snapshots/ab/abcdef….bin         content-addressed HTTP bodies, RDAP JSON, …
    files/                           imported evidence files
    agent/                           exact context packs sent to agents
    reports/                         generated reports
    repos/                           partial clones of public repositories
```

Database rows store paths relative to the investigation directory, so an export can be imported on another machine.

## The workbench

```bash
bastion
```

With no subcommand, Bastion opens the terminal interface on your last investigation, or on the welcome screen when you have none.

```text
┌ Welcome ──────────────────────┐  ┌ Environment ──────────────┐
│ Bastion                        │  │ Database        OK        │
│                               │  │ Claude Code     missing   │
│ New investigation             │  │ dig             OK        │
│ Open investigation            │  │ …                         │
│ Doctor                        │  └───────────────────────────┘
│ Help                          │
│                               │
│ Recent investigations         │
└───────────────────────────────┘
```

An investigation screen is always three panes: **Rail**, **Board**, and **Inspector**. The Rail has six destinations on keys `1`–`6`: Case, Entities, Evidence, Graph, Review, Jobs. The Inspector is a 44-column side pane; below 110 columns it becomes a bottom drawer (40% height). It is never hidden. Below 80 columns the Rail collapses to digits. The minimum comfortable size is 80×24. `z` zooms the Board; any key returns.

Motion only tells you about state: a skippable boot splash on cold start, braille job spinners, a slower ◆ agent pulse, known-size progress bars, a focus pulse, the Inspector drawer slide, graph hop reveals with `+` markers, toasts (refusals always say why), the Review confirm bar (it never auto-confirms), and a radar sweep while a passive collector is observing. `ui.motion = full | reduced | off`. `--plain`, a screen reader (`BASTION_PLAIN` or `OS_INT_PLAIN`), `NO_COLOR`, and `TERM=dumb` force off. Idle holds no timer. Palette **Theme** (`:theme`) cycles Cockpit Dark, Light, Mono, Phosphor, and Amber live; `y` saves, Esc reverts. `?` on that overlay reverts the preview and opens help.

Entities and Evidence are real tables (column headers, display-width truncation, `/` filter). `/` accepts `kind:ip`, `src:ct`, `prov:ai`, `sort:-seen`, and free text. Every fact row shows a provenance glyph (`●` collected, `◇` original, `✎` analyst, `◆` accepted AI; ASCII: `C X A *`) and a source count. The Inspector Sources tab is the full source chain for the selected object. History is per-object. Empty boards show a hint, not a fake `(no …)` row. Loading uses skeleton rows. Errors stay in an inline panel until you dismiss them with `x`.

```text
┌ Bastion ▸ Example Corp ▸ Case   TLP:AMBER            ◆ 0 to review  agent ● ──┐
│ Rail         │ Board                              │ Inspector              │
│ 1 Case       │ TARGETS                            │ Props  Sources  Notes  │
│ 2 Entities   │ DOM example.com          ● 3       │ DOM example.com        │
│ 3 Evidence   │                                    │ ● 3 facts from 2 srcs  │
│ 4 Graph      │                                    │                        │
│ 5 Review     │                                    │ SOURCES                │
│ 6 Jobs       │                                    │  S1 ● dns              │
├──────────────┴────────────────────────────────────┴────────────────────────┤
│ c collect  n new target  a ask agent  s search around  Ctrl+K commands  ?  │
└────────────────────────────────────────────────────────────────────────────┘
```

The footer is a context bar generated from the command registry for the focused pane. Press `?` for help generated from the same registry.

Background work (HTTP, DNS, TLS, subprocesses, agent calls, report rendering) runs on a job queue. The interface never waits on that I/O. Open **Jobs** (`6`) to watch a job. Cancel a job, open **Tools** or **Settings**, ingest a file, or run a playbook from the palette (`Ctrl+K` or `:`). Palette **Configure Agent** changes the active agent, an optional program override, the agent timeout, and the theme (`auto`, `dark`, `light`, `mono`, `phosphor`, `amber`). Preview palettes with `bastion theme preview --all` without opening the workbench.

Bastion remembers the last view, page, and agent thread for each investigation.

**Case** (`1`) is the home dashboard: TARGETS (kind, value, provenance, last collect), AT A GLANCE (entity and finding counts by provenance), and NEXT (proposals waiting, targets never collected). An empty case shows the shared empty widget, not a fake row. **Graph** (`4`) is an edge-labelled tree from the focused node. Heat strokes show how many sources back an edge. Cross-links are marked `(↑ seen)`. `Enter` focuses the selected node. `g` recenters. There is no braille canvas.

**Review** (`5`) is the only place AI, playbook, and merge proposals wait. Each row previews exactly what it will write and lists cited sources. `Shift+A` then `y` accepts. Enter never writes. A citation that points at a missing source blocks accept. Accepted AI items keep the ◆ glyph permanently. The CLI equivalent is `bastion review list|accept|reject` — accept and reject require `--yes` or an interactive `y`. There is no non-confirmed AI accept.

`--plain` (and `OS_INT_PLAIN`) is the screen-reader path: ASCII glyphs, motion off, and a linear Rail / Board / Inspector stack so a reader hears headings in order, not spinner churn.

### Command palette

Press `Ctrl+K` or `:`, then type to filter. Ingest, playbooks, tools, settings, audit, artifacts, marking, team, nearby, and unresolve live here only.

| Command | What it does |
| --- | --- |
| New Investigation | Create a case |
| Open Investigation | Switch case |
| New Page | Add a subject |
| Run Collectors | Default collectors for the current page (`c`) |
| Run DNS / RDAP / HTTP / TLS / Certificate Transparency / IP Intelligence | One collector |
| Run Email Identity Pack / Username Pack / Subdomain Expansion | One collector |
| Ingest file | STIX, MISP, CSV/JSON, or Evidence Batch |
| Run playbook | Bundled YAML or a file. Mode `run` / `dry-run` |
| Playbook prompt | Seed the agent question with suggested Actions |
| Watch playbook | Re-run collect steps; mode `dry-run` / `once` |
| Ask Agent | Question the active agent. Results land in Review |
| Generate Report | Markdown or JSON |
| Add Finding / Add Note | Analyst-authored records |
| Open Entities, Evidence, Graph, Review, Jobs | Jump to a Rail destination |
| Open Sources, Findings, Timeline, Notes, Audit, Tools, Artifacts, Agent History | Cut views: Inspector tabs or palette destinations |
| Set marking | Investigation TLP (`unmarked` or `TLP:*`) |
| Add team member | `owner` / `analyst` / `reader` |
| Nearby (country / prefix) | List co-located entities |
| Object View | Typed properties, catalogued links, sources, and findings (`Enter` also opens) |
| Graph | Edge-labelled tree of entities and relationships (`g`) |
| Search Around | Expand 1–N hops from the selection and merge into Graph (`s`) |
| Configure Agent | Agent profile and theme |
| Doctor | Environment checks |
| Help | Keyboard overlay |
| Cancel Running Job | Cancel the selected job |
| Unresolve entity | Propose unresolving the current bag. Opens a y-confirm overlay. Enter never writes. |

## Building a case

### From the workbench

1. `n` on the welcome screen. Enter a name and an optional description. The description is used as the executive summary of a Markdown report.
2. `n` again. Pick a page type with `Left` / `Right` and enter the target. The form shows an example for that type (`example.com`, `192.0.2.15`, `AS13335`, …).
3. `c` on Case to collect on the selected target (passive collectors only).
4. Open **Entities** (`2`) or **Evidence** (`3`). Sort and filter with `/` (`kind:dom`, `prov:ai`, `sort:-seen`). The Inspector shows the selected record (Props, Sources, Notes, History). Sources lists the chain with provenance glyphs. History is scoped to that single object. Press `Enter` on an entity to open **Object View**. Press `g` to open **Graph**, then `s` to Search Around. On Graph, `Enter` focuses the node (the tree re-roots); `g` recenters.
5. `e` edits the current page's notes in your editor (`ui.editor`, then `$VISUAL`, then `$EDITOR`, then `vi`) from Case, Entities (including the Notes tab), or Evidence. Bastion suspends the terminal UI, runs the editor, and reloads the note when the editor exits. Notes also live on the Inspector Notes tab.
6. Add a finding from the palette when you want to record a conclusion. Cite sources by short id (`S-1, S-4`). A finding you add this way is provenance `analyst`.

### From the shell

```bash
bastion new "Example Corp" --description "Public website and mail"
bastion collect domain example.com --investigation "Example Corp"
bastion open "Example Corp"
```

`open` and most investigation arguments accept the name, the UUID, or a unique UUID prefix. `bastion list` prints name, id prefix, and counts of pages, sources, findings, and entities.

`/` and `Ctrl+F` filter the current table on Entities, Evidence, Jobs, and Tools (`kind:ip src:ct prov:ai sort:-seen` plus free text). On other views they search the case: FTS5 over entities, sources, findings, notes, and events, plus substring matches for pages, artifacts, and agent runs. `Enter` jumps to a search hit or applies the table filter. Shell equivalent: `bastion search CASE "example.com"`.

### Object View

Object View is the typed reading of one entity or page: property groups from the [ontology](ontology.md), linked objects grouped by catalog verb, supporting sources, and findings.

- From **Entities**, press `Enter` to open the highlighted row.
- From **Case**, press `Enter` to open the current page (its primary entity when it has one).
- Palette: **Object View** uses the same rules; a leftover entity is never reused.
- `Esc` returns to the screen you came from.

Identity is always shown, so every object has at least one property group. Known relationship verbs use the link-type catalog (`resolves_to`, `subdomain_of`, …). Unknown snake_case verbs still store and appear under **Other**. Accepting an agent Action records who and when. `PROPOSE_RESOLVE` / `PROPOSE_UNRESOLVE` / `RUN_PLAYBOOK` / `ASSERT_FINDING_TEMPLATE` apply only after accept. `RUN_PLAYBOOK` may only name a bundled id.

When the object is a resolved canonical, Object View lists **Constituents** (the absorbed records). Sources and links from both sides stay visible.

## Graph and Search Around

Graph is an edge-labelled tree from the focused node (TUI-first; there is no embedded webview). Nodes are entities. Edges are relationships. The Inspector reuses Object View data for the selected node.

- Press `g`, pick **Graph** on the Rail (`4`), or run the palette command **Graph**. The seed is the current entity (Entities highlight, Object View, or the page's primary entity). If none is focused, the first entity is used. Opening Graph expands **1 hop**.
- Press `s` or the palette command **Search Around** to expand **2 hops** from the current selection. On an open Graph, those hops **merge** into the tree. From any other screen, Search Around opens Graph at 2 hops. The CLI seed may be an `E-n` short-ref, a UUID, or the entity's unique value (`example.com`).
- `+` / `-` change hop depth and re-query from the original seed (0–8). `hops` follows the last result's `hops_used`.
- Press `t` to toggle the **time lens** on Graph, Evidence, or Entities. The facet strip counts the unfiltered set by entity kind, top link types, and provenance. Palette **Previous facet** / **Next facet** / **Apply facet** move and apply a facet; `x` clears filters.
- Render caps are **200 nodes** and **400 edges**. Crossing either threshold warns and asks for confirm before the first 200 / 400 are drawn. A capped result is labelled in the status line.
- `Enter` focuses the selected node (the tree re-roots there). `g` recenters Search Around on that node. Palette **Object View** still opens the typed reading. `Esc` returns to the screen that opened Graph. The Entities table is unchanged: `Enter` there still opens Object View.

Empty investigations do not crash: Graph shows an empty neighborhood and a collect hint.

Resolved constituents are hidden: the graph shows **one node** for the canonical. Search Around from a constituent seed starts at the canonical.

### Graph intelligence

Beyond Search Around, Bastion can answer path and structure questions on the same snapshot:

- **Shortest paths** — `bastion graph path CASE FROM TO [--directed] [--max-hops 8] [--max-paths 3] [--as-of RFC3339] [--known-at RFC3339]` (or palette **Shortest path…** from a selected entity). Exact shortest hop length; deterministic UUID tie-breaking; undirected by default. API accepts optional `max_marking`.
- **Common neighbors** — `bastion graph common CASE LEFT RIGHT [--as-of …] [--known-at …]` (palette **Common neighbors…**). Jaccard and Adamic–Adar over undirected neighbors. API accepts optional `max_marking`.
- **Link prediction** — `bastion graph predict CASE [--entity E-n|value] [--min-common 1] [--limit 20] [--as-of …] [--json]`. Deterministic missing-edge leads ranked by Adamic–Adar (then Jaccard, common neighbors, canonical pair id), with preferential-attachment (`deg(a)×deg(b)`) on each lead. Enumerates 2-hop candidates via shared neighbors — never a naïve all-pairs scan. Self-loops, existing relationships, and absorbed entities are excluded. Leads are `ANL` analytical only (`analytical_lead_only` / `never_auto_link` / `never_writes_store`) and **never** auto-create relationships. The embedded UI **Intel → Link Discovery** studio ranks candidates with score tiers, shared-neighbor evidence chips, Graph pair+neighbor highlighting, and an explicit **Draft ACH Hypothesis** promotion (analyst must confirm; uses `POST …/hypotheses`). The Graph Workbench **Suggested Links** overlay still renders dashed edges with a human-in-the-loop **Author Link…** handoff. API: `GET /v1/investigations/{id}/graph/predict` accepts `entity_id`, `min_common`, `limit`, `as_of`, `known_at`, and `max_marking`.
- **Connected components** — `bastion graph components CASE [--min-size N] [--as-of …]` (palette **Graph components**). Weakly connected clusters, density, and top hubs. API accepts optional `max_marking`.
- **Bridges & articulations** — `bastion graph bridges CASE [--as-of …]` (palette **Graph bridges**). Iterative Tarjan; parallel edges between the same pair are never bridges. API accepts optional `max_marking`.
- **Centrality** — `bastion graph centrality CASE [--top N] [--directed] [--as-of …] [--known-at …] [--max-marking MARKING] [--json]`. PageRank (default undirected co-linkage), Brandes betweenness, and k-core; deterministic UUID tie-breaking. In the workbench, press `i` (or palette **Graph intelligence**) for the same metrics plus communities, bridges, pattern-of-life cadence, and co-occurrence leads. Sub-panes: `u` centrality, `w` pattern-of-life, `d` co-occurrence; `[` / `]` cycle. Enter focuses Graph on a highlighted entity. Co-occurrence rows are labelled **ANL** analytical leads and never auto-link.
- **Communities** — `bastion graph communities CASE [--min-size N] [--as-of …] [--known-at …] [--max-marking MARKING] [--json]`. Deterministic Label Propagation with Newman–Girvan modularity and conductance.
- **Graph Structural Analytics Studio (embedded UI)** — Intel → **Network Analytics** (`web/src/features/analytics/`) is the Gotham structural workbench over the same pure engines: Key Players (sortable PageRank / betweenness / degree / k-core leaderboard), Paths & Bridges (A→B shortest path + bridge/articulation highlight), and Communities & Motifs (cluster cards + triangle/star/shared-pivot/cycle detector). Every panel honors a TLP ceiling (`max_marking`) and deep-links via **Inspect** / **Highlight in Graph** / **Open in Graph**.
- **Pattern-of-life** — `bastion graph pattern-of-life CASE [--entity E-n|value] [--tz-offset MINUTES] [--bucket-secs SECS] [--z-threshold Z] [--as-of …] [--max-marking …] [--json]`. Hour-of-day / day-of-week heatmaps (optional timezone offset), Shannon cadence entropy, quiet gaps, and burst buckets (z-score; tiny 1-event cases never false-alarm). Analytical only — never writes the store. The embedded UI Intel rail hosts the same engines in the **Pattern-of-Life Visual Studio** (7×24 cadence heatmap, burst strip, entity focus / timezone / bucket / z-threshold controls).
- **Temporal co-occurrence** — `bastion graph co-occurrence CASE [--window-secs SECS] [--min-count N] [--limit N] [--as-of …] [--max-marking …] [--json]`. Two-pointer sweep over dated observations; Jaccard per pair; ranked leads. This is an `ANL`-level inspection — **never** an automatic link or identity merge (distinct from `bastion cooccur`, which lists shared Event/source/window pairs). The Intel PoL Studio embeds the co-occurrence explorer (window / min-count controls, strength bars, Inspect / Open in Graph) beside the cadence heatmap.
- **Bi-temporal diff** — `bastion graph diff CASE --from RFC3339 --to RFC3339 [--known-at RFC3339] [--json]`. Lists relationships/assertions added or removed between two valid-time snapshots, plus property keys whose active values changed.
- **Structural motifs** — `bastion graph motifs CASE [--min-star-degree 3] [--min-shared-pivots 2] [--limit 50] [--max-marking …] [--as-of …] [--json]`. Triangles (canonical `u < v < w`), hub-and-spoke stars, and shared-pivot bicliques; deterministic UUID ordering; `truncated` when a family hits `--limit` (1..=500).
- **Bounded cycles** — `bastion graph cycles CASE [--directed|--undirected] [--max-len 5] [--limit 50] [--max-marking …] [--json]`. Directed by default (`from → to`); undirected cycles require length ≥ 3. Canonical rotate/dedupe; visit budget keeps dense graphs safe. Bounds: `max_len` 2..=8, `limit` 1..=500.
- **Ego-network diff** — `bastion graph ego-diff CASE ENTITY --from RFC3339 --to RFC3339 [--depth 2] [--as-of-axis valid_time|transaction_time] [--known-at …] [--max-marking …] [--json]`. Depth-hop neighborhood delta (entities / relationships / property assertion value sets). Rejects `from > to` and out-of-range depth (1..=6).
- **Time-bounded links** — `bastion graph link CASE FROM KIND TO [--valid-from RFC3339] [--valid-to RFC3339]` and `bastion graph set-validity CASE R-n [--valid-from …] [--valid-to …]`. Open ends are unbounded; inverted ranges are refused.
- **Pinned analytical lenses (embedded UI)** — On Graph Workbench and Triad, **Lenses** pins the current layout, search/kind/provenance filters, TLP ceiling, temporal as-of / diff stamps, and selection into a Saved View whose description carries a typed `os-int:graph-lens-v1:` JSON envelope (query stays a valid OQL placeholder). **Apply Lens** restores the snapshot; **Delete** uses the existing views API. Session-only Triad lenses remain available beside pinned ones.
- **Presentation export (embedded UI)** — **Export** renders a deterministic dark Gotham SVG (TLP banners, lens caption, EntityKind colors, COL/EXT/ANL/AI badges, legend), optional PNG via canvas, visible-subgraph GraphML, or copy-SVG. Strict XML escaping; no external font/image/script URLs.
- **Graph Canvas 2.0 (embedded UI)** — Graph Workbench Search Around toolbar (seed, 1–3 hops, kind/provenance/predicate filters, live TLP ceiling, bi-temporal `as_of` + `valid`/`recorded` axis), deterministic Force / Radial / Hierarchy / Community layouts, click-to-pin, Fit / Fit-to-Selection, structural overlays (community colors, centrality sizing, bridge/articulation halos, shortest-path highlight), synchronized mini-map, and an inspector drawer with provenance, Admiralty, TLP, Object Explorer / Search Around / Bi-Temporal / Timeline jumps, and a confirm-gated **Add Analyst Link** (`ANL` via `POST …/relationships` — never silent AI writeback). Overlay payload: `GET /v1/investigations/{id}/graph/workbench`. JSON/CSV export of the visible subgraph is local-only.

`--as-of` filters edges (and assertions) by their valid-time window; optional `--known-at` is the transaction-time ceiling (`created_at` / `asserted_at`). Path / common / components / bridges / centrality / communities / motifs / cycles / ego-diff / predict apply `--max-marking` (HTTP `max_marking`) before analysis so above-ceiling records never appear. All of the above accept `--json` where listed. The HTTP API mirrors graph intel under `/v1/investigations/{id}/graph/…` (including `/graph/predict`, `/graph/motifs`, `/graph/cycles`, `/graph/ego-diff`) and pattern-of-life / co-occurrence under `/v1/investigations/{id}/analytics/…`.

### Collector snapshot delta

Re-running passive collectors (DNS, CT, RDAP, HTTP headers, …) over time surfaces infrastructure drift. `bastion diff` compares two snapshots of the same case without active probing:

- **Time-window** — `bastion diff CASE --from RFC3339 --to RFC3339 [--collector dns] [--max-marking tlp:green]`. Bi-temporal `as_of` snapshots; optional collector scope.
- **Source/run** — `bastion diff CASE --base-source S-1 --head-source S-2` (UUID also accepted).
- **Latest two runs** — `bastion diff CASE --collector dns --latest`.

Output lists appeared / disappeared / changed entities, relationships, and property assertions with provenance preserved (`COL` / `EXT` / `ANL` / `AI`). Absorbed (merged-away) entities are skipped. `--max-marking` redacts **before** diffing so above-ceiling records never appear in counts or items. `--json` and `--markdown` select machine-readable forms. Do not mix `--from`/`--to` with `--base-source`/`--head-source`. The HTTP API mirrors this under `GET /v1/investigations/{id}/diff`, with a Snapshots ledger at `GET …/snapshots` and pair diff at `GET …/snapshots/diff` (alias `…/snapshots/delta`; `from`/`to` or `base_id`/`head_id`).

**Snapshot Delta-Diffing Studio (embedded UI)** — Rail **Snapshot Δ** (`g s`) opens the Gotham Snapshot Delta-Diffing Visual Studio: executive telemetry (snapshot / collector / target counts + `+Added` / `−Removed` / `~Changed`), a filterable timeline rail with Base A / Compare B selection and one-click **Latest vs Previous**, a visual delta explorer with provenance pills plus **Inspect** / **Open in Graph** deep links, and an optional TLP ceiling. Read-only over stored passive collector runs — never probes, never executes a shell, never writebacks.

**Passive Playbook & Collection Orchestration Studio (embedded UI)** — Rail **Playbooks** opens the catalog of bundled passive playbooks, a step pipeline blueprint (collector / expected `COL`/`EXT` provenance / safety), a dry-run planner with entity target selection under the active TLP ceiling, and collection run history with **Inspect** / **Open in Graph** deep links. Dry-run plans never write SQLite or call the network; live collection stays on `bastion playbook run` / the TUI job runner. Active tools are refused.

**Passive Collector & Sidecar Registry Studio (embedded UI)** — Rail **Collectors** (`g n`) lists every built-in passive collector and any configured `[[collectors.external]]` / `[[tools.custom]]` sidecar, with `COL` provenance badges, passive-only lock pills, supported entity-kind chips, and optional case snapshot coverage under the active TLP ceiling (`GET /v1/collectors/studio`). The compatibility matrix maps entity kinds to admitted passive collectors and deep-links to **Playbooks**. **Policy & Safety Posture** verifies the hard invariants: passive-only built-ins, active sidecars refused, no shell execution, provenance lock `COL`, and untrusted collected-data fencing. **Sidecar Manifest Dry-Run Validator** accepts TOML or JSON and calls `POST /v1/collectors/validate-manifest` — zero execution, zero writeback. Export the visible catalog as JSON or CSV.

**Investigation Blueprints & Guided Onboarding Studio (embedded UI)** — Rail **Blueprints** (`g 2`) lists four curated passive templates: Infrastructure Attribution, Corporate Beneficial Ownership, Coordinated Information Network, and Threat Actor Tracking. Each card shows recommended passive collectors and, for the active case, live `X new · Y already present` counts (`GET /v1/blueprints/studio`). Toggle schemas, watchlists, saved views, and starter ACH hypotheses, pick a TLP marking, run **Dry-Run Preview** (`dry_run: true`), then **Apply Blueprint** (`dry_run: false`) after an explicit confirmation. Repeated applies skip existing canonical names and write a hash-chained `blueprint_apply` audit row. Starter hypotheses are analyst-seeded (`ANL`), never `COL` or `AI`. Export the catalog as JSON.

## Timeline and geospatial

Time and place are first-class. The time lens overlays **collection log rows** (`T-n`) and **Event objects** (`C-n`) on Evidence and Graph. An Event is an instant when `ended_at` is absent, otherwise an interval. STIX `first_observed` / `last_observed` and Evidence Batch `events` import as Events. Observation-hash changes and diagnostic flips also promote Events (`change_intelligence` on the field bag). Agent-suggested findings still require accept.

**Case Timeline & Activity Forensics Studio (embedded UI)** — Rail **Timeline** (`l`) opens the unified multi-track studio over `GET /v1/investigations/{id}/timeline`: stacked activity histogram with brush zoom, track toggles (Observation / Assertion / Relationship / Snapshot / Watch Trigger / Audit), Recorded-vs-Valid axis, provenance chips, TLP ceiling, entity focus, event forensics drawer with Inspect / Open in Graph deep links, and CSV/JSON export of the filtered view. Server-side `track_counts` and histogram `buckets` are deterministic — no client-side density guesswork. `max_marking` redacts every track before assembly.

- Press `t` on Evidence, Graph, or Entities, or the palette command **Open Timeline**.
- Palette **Previous facet** / **Next facet** / **Apply facet** filter the overlay by entity (resolution bags included). `x` clears the filter.
- `Enter` on a row with a linked entity opens Object View. `Esc` returns to the same selection.
- Palette **Nearby** lists entities that share a `country` or `prefix`. `Esc` restores the previous list and selection. Empty data does not crash.

Co-occurrence (`bastion cooccur`) prints pairs that share an Event, a cited source, or a time window (default 24 hours).

Cross-case pivot (`bastion pivot`) finds the same canonical entity value across investigations. `pivot lookup` lists every visible occurrence of a value; `pivot overlaps` lists keys shared by at least `--min-cases` cases (default 2). Absorbed (merged-away) entities are skipped. With `--max-marking`, every case is redacted at that TLP ceiling before keys are extracted, and cases whose own marking exceeds the ceiling are omitted entirely — above-ceiling entities never increment `case_count` or appear in overlaps. The embedded UI **Bridge Matrix** tab (`GET /v1/pivot/matrix?ceiling=…&kind=…&min_cases=…`) adds a deterministic case-pair overlap heatmap plus bridge-entity occurrences (short refs, markings, provenance) under the same TLP isolation rules — no schema or archive bump.

```bash
bastion geojson "Example Corp" -o ./example.geojson
bastion export "Example Corp" --format geojson -o ./example.geojson
bastion cooccur "Example Corp" --window 24
bastion pivot lookup EXAMPLE.COM. --kind domain --json
bastion pivot overlaps --min-cases 2 --max-marking tlp:green --json
curl -s -H "Authorization: Bearer $TOKEN" \
  "http://127.0.0.1:8787/v1/pivot/matrix?ceiling=tlp:green&min_cases=2"
```

GeoJSON is a FeatureCollection of Points and envelope Polygons plus properties (`kind`, `value`, `country`, `prefix`, `geo_source`, `canonical_id`). It is not the investigation archive.

**Geo Map Studio (embedded UI)** — Rail **Geo Map** (`g m`) opens the offline SVG world map over `GET /v1/investigations/{id}/geo/studio`. Pins keep provenance badges (`COL` / `EXT` / `ANL` / `AI`) and TLP markings. Radius chips (`10` / `50` / `250` / `1000` km) rebuild deterministic co-location clusters. Sub-tabs cover **Map & Points**, **Co-Location Clusters**, and **Infrastructure (Country / ASN / CIDR)**. The studio honours the TLP ceiling and bi-temporal `as_of` scrubber, and exports the redacted slice as GeoJSON or RFC 4180 CSV. Inspect Entity / Open in Graph deep-link into the Object Explorer and Graph Workbench. The map never loads tiles or calls the network.

## Entity resolution

Merge records that are the same real-world thing without destroying history. Unresolve is always available. Candidate pairs never auto-merge.

**Entity Resolution & Conflict Triage Studio (embedded UI)** — Rail **Resolution** (`g r`) opens duplicate candidates, property-conflict triage, and the not-same registry under the global TLP ceiling. **Confirm Reversible Merge** requires a survivor, rationale, and explicit confirmation, then writes the V17 ledger. **Mark Not-Same** records a rejection so the pair does not resurface.

## Markings, audit, and team

Case and the title bar show the investigation marking (`unmarked` or `TLP:CLEAR` / `GREEN` / `AMBER` / `AMBER+STRICT` / `RED`). Palette **Set marking** cycles the investigation label. Object markings are CLI-only (`bastion marking set … --entity E-1`). Export and report accept `--max-marking` to release a zero-leakage slice at a TLP ceiling (higher-marked records and dangling references are stripped; the Markdown report adds a **Redaction Notice**). The **Audit** screen lists append-only governance events (merges, accepted Actions, playbook runs, exports, marking and membership changes). That log is not the investigative Timeline. Each investigation's audit rows are SHA-256 hash-chained (`prev_hash` / `hash`); `bastion audit verify` and `bastion doctor` recompute the chain.

**Audit Chain Explorer Studio (embedded UI)** — Rail **Audit Chain** (`g 3`) opens the forensic custody explorer over `GET /v1/investigations/{id}/audit/studio`. The banner reports `CHAIN VERIFIED · SHA-256` with genesis → tip pills, or `CHAIN BREAK DETECTED` with the exact broken sequence. Telemetry covers actor counts, event-kind distribution, sensitive actions, and a daily activity bar chart. Filters (`event_kind`, `actor`, `from`/`to`, `q`) reload the TLP-redacted ledger; clicking a row opens `prev_hash → event_hash`, reason, redaction indicator, and pretty-printed JSON. Export a JSON verification certificate, CSV ledger, or Markdown forensic report from the already redacted payload. The global marking ceiling is enforced: above-ceiling cases 404, and searching a hidden label cannot reveal it. Deleting a case is owner-only (it removes that case's audit log with the investigation without invalidating other cases). `[identity] user_id` matching is case-insensitive.

```bash
bastion marking set "Example Corp" TLP:AMBER
bastion audit list "Example Corp"
bastion audit verify "Example Corp"
bastion audit verify
```

### Release signing (chain of custody)

Exported deliverables (Format 5 archives, STIX bundles, GraphML/CSV, HTML dossiers, or any file/directory set) can carry an Ed25519 attestation for offline chain-of-custody checks. Signing is optional and does not change archive Format 5 or the SQLite schema.

```bash
bastion release keygen --output ./keys/analyst.key --label analyst
bastion release sign ./example-corp-green --key ./keys/analyst.key --case "Example Corp" --max-marking tlp:green
bastion release verify ./example-corp-green \
  --attestation ./example-corp-green/release-attestation.json \
  --public-key ./keys/analyst.key.pub
```

`release verify` is offline: it needs no `--data-dir`. Trust comes from the `--public-key` you supply (a `.pub` file or 64-hex verifying key), not from the self-reported key inside the attestation. With `--case`, signing embeds the case id and current audit-chain tip and appends `release_signed` to the hash-chained audit log (`bastion doctor` still reports the chain OK). Private key bytes are never printed; on Unix the private key file mode is `0600`.

Competing hypotheses use Analysis of Competing Hypotheses (ACH). Add theories, link evidence with a stance (`supports` / `refutes` / `neutral`), then rank by fewest weighted inconsistencies:

```bash
bastion hypothesis add "Example Corp" "Compromised registrar"
bastion hypothesis add "Example Corp" "Benign CDN" --statement "Traffic is proxied"
bastion hypothesis link "Example Corp" H-1 S-1 --stance refutes --weight high
bastion hypothesis link "Example Corp" H-2 S-1 --stance supports
bastion hypothesis matrix "Example Corp"
bastion hypothesis status "Example Corp" H-1 supported
```

In the embedded SPA, open **ACH Studio** (`g a`, Left Rail, or Command Palette). The ACH Matrix & NATO Admiralty Corroboration Studio ranks competing hypotheses by fewest weighted inconsistencies (Heuer), highlights diagnostic evidence rows, cycles cells through Consistent / Inconsistent / Neutral / N/A (explicit analyst writes with `ANL` provenance), and surfaces a 6×6 A1–F6 Admiralty heatmap plus corroboration / conflict callouts with **Inspect** and **Open in Graph** deep links. Optional TLP ceiling (`?max_marking=`) redacts ACH reads and corroboration. AI may only propose via `PROPOSE_HYPOTHESIS` (Review accept required; accepted rows keep `agent` provenance). The TUI ACH board (`v` / palette **ACH matrix**) remains available for terminal workflows. Reports include a **Competing Hypotheses (ACH Matrix)** section when the case has hypotheses.

In the embedded SPA, open **ACH Sim** (`g [`, Left Rail, or Command Palette) for the ACH Hypothesis Sensitivity & What-If Scenario Simulator. The executive banner shows a 0–100 robustness gauge and `ROBUST` / `SENSITIVE` / `FRAGILE` / `INSUFFICIENT DATA` verdict (`GET …/ach/sensitivity`). The five-scenario stress-test matrix compares Baseline, No AI, High-NATO, NATO-Weighted, and Deception with `LEADER FLIP` pills. The leave-one-out table ranks critical evidence by flip impact and diagnosticity and can exclude items in the simulator. The what-if panel toggles Exclude AI, NATO Weighted, minimum NATO reliability, excluded evidence, and temporary cell rating overrides, then runs `POST …/ach/simulate` and shows baseline vs simulated ranking bars. Honour the global TLP ceiling. Pivot to ACH Matrix, Evidence Vault, or Release Gate. Export the already-redacted ACH Sensitivity Analysis Report as JSON, CSV, or Markdown. The studio is read-only.

```bash
bastion team add "Example Corp" bob --role analyst
```

### Ontology Query Language (OQL)

Typed boolean queries over visible, non-absorbed entities. Precedence is `OR` < `AND` < `NOT` < `(…)`. Optional `ORDER BY label|kind|degree|created_at [ASC|DESC]` (UUID tie-break) and `LIMIT n`. Predicates include `kind`, `label`, `provenance` (`COL`/`EXT`/`ANL`/`AI`), `marking` / `marking <=`, `tag`, `prop.<key>`, `admiralty >= A1..F6`, `degree`, `has rel <kind>`, and `within N hops of "<uuid-or-label>"` (`N` in 1..=6). Apply `--as-of` / `--known-at` and `--max-marking` **before** evaluation so redacted neighbors cannot inflate `degree` or hop reachability.

```bash
bastion oql 'kind = domain AND degree >= 1' --case "Example Corp"
bastion oql 'within 2 hops of "Example Corp" ORDER BY degree DESC LIMIT 10' --case "Example Corp" --json
bastion view save domains --query 'kind = domain' --max-marking tlp:green --case "Example Corp"
bastion view list --case "Example Corp"
bastion view run domains --case "Example Corp" --max-marking tlp:amber
bastion view delete domains --case "Example Corp"
```

When a saved view has a default marking ceiling and the caller also passes `--max-marking`, the **stricter** (lower) ceiling wins.

In the embedded SPA, press `\` (or Command Palette **Toggle Split Pane**) to open a secondary studio beside the current workbench. From `⌘K` / `Ctrl+K`, `Enter` opens the highlighted studio in the primary pane and `Shift+Enter` (or the row **Split** pill) opens it in the secondary Split View pane without replacing the primary studio. Layout presets from `GET …/workbench/layouts` recommend Graph + Object Explorer, Graph + Timeline, Geo Map + Pattern of Life, and other analytical splits from TLP-redacted case signals. Drag the divider or use Arrow keys to resize; Swap / Close sit on the pane headers. URL query params `view`, `split`, `ratio`, and `entity` restore a multi-pane workspace. Both panes share the selected entity, TLP ceiling, and `as_of` / `known_at` context when **Sync Selection** is on.

In the embedded SPA, open **Dossier 360** (`g z`, Left Rail, or Command Palette) for the Entity Dossier 360 & Relationship Deep-Dive Studio. The Object View header shows marking, provenance, NATO best grade, degree, and reliability posture, with AI-only / single-source callouts when applicable. Property assertions flag conflicting values, the relationship matrix pivots to a neighbor's 360° dossier, and evidence / cross-case / ACH / watchlist / V17 merge panels honour the global TLP ceiling plus `as_of` / `known_at` (`GET …/entities/{entity_id}/dossier-360`). Copy `[[entity:<id>]]` or download a JSON/Markdown brief. **Find Paths** opens the Pathfinding Studio with the focused entity as source. **Compare** opens the Entity Comparison Studio with the focused entity seeded. The studio is read-only.

In the embedded SPA, open **Ego Net** (`g ]`, Left Rail, or Command Palette) for the Ego-Network & N-Hop Subgraph Extraction Studio. Pick a seed entity (defaults to the current selection or the highest-degree visible entity), set hop depth `1`–`4`, direction (`Both` / `Outbound` / `Inbound`), provenance and entity-kind filters, and a max-node cap (`GET …/graph/ego/{entity_id}/studio`). The concentric radial canvas places the seed at the center and draws dashed hop rings `H1`–`H4`. Click a node to inspect it, or **Re-center** to extract a new ego-network around that node or a frontier row. KPI chips show nodes, edges, ego density, clustering coefficient, and frontier count. Pivot to Dossier 360, Pathfinder, or Graph Canvas. Export the already-redacted subgraph as JSON, GraphML, CSV, or Mermaid. Honour the global TLP ceiling plus `as_of` / `known_at`. The studio is read-only.

In the embedded SPA, open **Pathfinder** (`g 1`, Left Rail, or Command Palette) for the Graph Pathfinding, K-Shortest Paths & Flow Chokepoint Studio. Pick source and target entities, swap them, and choose Undirected/Directed plus Hops / Confidence / Provenance-Weighted ranking (`POST …/pathfinding/analyze`). Predicate chips and what-if exclusion chips (including **Test Removal** on mandatory bridges) immediately re-analyze resilience. The layered SVG diagram highlights mandatory chokepoints and dashed amber AI-dependent edges; clicking a node opens its Dossier 360. Ranked paths and min-cut panels honour the global TLP ceiling plus `as_of` / `known_at`. Export the already-redacted brief as JSON, CSV, or Markdown. The studio is read-only.

In the embedded SPA, open **Compare** (`g 4`, Left Rail, or Command Palette) for the Entity Comparison & Side-by-Side Diff Matrix Studio. Add 2–4 visible entities (or use top-degree chips), then inspect pairwise Jaccard overlap, shortest-hop distance, composite similarity verdicts, aligned property diffs (`All Keys` / `Differences Only` / `Shared Only`), shared neighbors, and shared evidence (`POST …/compare/entities`). **Run Pathfinder** opens Pathfinder for a pair; shared neighbors pivot into Dossier 360. Honour the global TLP ceiling plus `as_of` / `known_at`. Export the already-redacted brief as JSON, CSV, or Markdown. The studio is read-only.

In the embedded SPA, open **Blind Spots** (`g .`, Left Rail, or Command Palette) for the Adversarial Red-Team Coverage & Blind-Spot Analysis Studio. The studio calls `GET …/blindspots/studio` after TLP redaction and scores a 0–100 Analytical Resilience Scorecard with posture (`resilient` / `watch` / `fragile` / `critical`), severity counts, and category chips. Switch between **Blind-Spot Backlog** (ranked findings plus a red-team inspector with explanation, remediation, provenance badges, and 1-click pivots into Playbooks, Collectors, ACH Studio, Evidence Vault, Assertions, Dossier 360, and Release Gate) and **Collector Coverage Matrix** (entity-kind × passive-collector heatmap). Set `stale_days`, severity, category, and TLP ceiling. Export the already-redacted debrief as JSON, CSV, or Markdown. Honour the global TLP ceiling plus `as_of` / `known_at`. The studio is read-only, never executes collectors, and never writes case data.

In the embedded SPA, open **Identifiers** (`g '`, Left Rail, or Command Palette) for the Entity Alias, Identifier & Handle Correlation Studio. The studio calls `GET …/identifiers/studio` after TLP redaction and extracts emails, domains, IPs, handles, phones, hashes, URIs, and aliases from visible entity names, aliases, properties, active assertions, and linked evidence metadata. KPI chips show unique identifiers, shared identifiers, high/critical collisions, collision pairs, and provenance mix. Click a kind pill to filter. Use search, **Shared Only**, kind / risk / provenance filters, and the TLP ceiling. Switch between **Identifier Directory** and **Collision Pairs** (same-kind merge candidates vs cross-kind infrastructure links). The inspector lists raw variants, provenance badges (`COL`/`EXT`/`ANL`/`AI`), and every linked sighting, with 1-click pivots into Entity Resolution, Dossier 360, Ego Net, and Graph Canvas. Export the already-redacted briefing as JSON, CSV, or Markdown. Collision findings are advisory only — pivot to Entity Resolution for human-reviewed merge decisions. Honour the global TLP ceiling plus `as_of` / `known_at`. The studio is read-only and never auto-merges.

In the embedded SPA, open **Anomalies** (`g ;`, Left Rail, or Command Palette) for the Temporal Anomaly & Activity Burst Detector Studio. The studio calls `GET …/anomalies/studio` after TLP redaction and ranks unusual activity bursts, sudden dormancy/silence drops, co-occurrence spikes, and relationship/confidence surges. Set bucket granularity (`Hour` / `Day` / `Week`), rolling window, z-threshold, and min events; click a sparkline bucket to filter the ranked feed; inspect baseline versus observed math, provenance badges (`COL`/`EXT`/`ANL`/`AI`), and linked entities/events/relationships. Pivot into Dossier 360, Ego Net, Timeline, or Temporal Replay. Export the already-redacted briefing as JSON, CSV, or Markdown. Honour the global TLP ceiling plus `as_of` / `known_at`. The studio is read-only.

In the embedded SPA, open **Replay** (`g 5`, Left Rail, or Command Palette) for the Temporal Replay & Graph Evolution Studio. Scrub or play discrete TLP-redacted keyframes (`GET …/temporal/replay`) to see which entities, relationships, property assertions, evidence, and ACH hypotheses entered, changed, or were superseded. The transport bar offers play/pause at 0.5× / 1× / 2×, step, jump, a keyframe scrubber, and an activity sparkline. Bookmark frames in memory, compare any two frames, filter by `max_frames` / `known_at` / kind / `min_confidence`, and pivot a node into Entity Inspector or Dossier 360. Export the already-redacted timeline as JSON or CSV. The studio is read-only.

In the embedded SPA, open **Health** (`g 6`, Left Rail, or Command Palette) for the Ontology Health, Quality & Coverage Diagnostics Studio. The executive banner shows a 0–100 radial score, letter grade, severity pills, and coverage ratios. The dimension matrix filters seven categories (`GET …/health/studio`). The triage queue lists deterministic findings with provenance badges, remediation hints, and one-click Inspect / Dossier 360 / target-studio pivots. Filter by severity, category, search text, and `stale_days`. Honour the global TLP ceiling plus `as_of` / `known_at`. Export the already-redacted scorecard as JSON, CSV, or Markdown. The studio is read-only.

In the embedded SPA, open **Bulk Triage** (`g 7`, Left Rail, or Command Palette) for the Bulk Triage & Multi-Entity Batch Operations Studio. Filter the visible case entities, select up to 100 rows, compose a batch operation, and click **Preview Dry-Run Diff** (`POST …/triage/batch` with `dry_run` default true). Apply stays disabled until the preview is fresh and the audit reason is non-empty. **Apply Batch (Audited)** writes only changed entities, preserves provenance, and returns the SHA-256 `audit_event_id`. Export the already-redacted diff as JSON or CSV. Pivot to Audit Chain or Dossier 360 after commit.

In the embedded SPA, open **Relationships** (`g 8`, Left Rail, or Command Palette) for the Relationship & Link Intelligence Matrix Studio. The KPI bar shows total visible links, corroboration rate, AI-only links, reciprocal pairs, and average confidence. Click an Entity-Kind × Entity-Kind heatmap cell to filter the ranked table (`GET …/relationships/studio`). Filter by search text, relationship kind, provenance pills (`COL`/`EXT`/`ANL`/`AI`), minimum confidence, uncorroborated-only, and risk flags. Honour the global TLP ceiling plus `as_of` / `known_at`. Pivot to Inspect, Dossier 360, or Pathfinder. Export the already-redacted rows as JSON or CSV. The studio is read-only.

In the embedded SPA, open **Case Diff** (`g =`, Left Rail, or Command Palette) for the Cross-Case Investigation Diff & Overlap Comparison Studio. Select Case B from other visible investigations, choose match mode (`exact` / `normalized` / `identifier`), and optionally filter by entity kind or search (`GET …/compare-case/{other_id}/studio`). The KPI strip shows left/right/shared/exclusive counts, divergent entities, attribute conflicts, shared evidence, and Jaccard entity/evidence overlap bars plus a per-kind breakdown. The four-tab workbench lists matched pairs with expandable side-by-side attribute diffs, left-only exclusive entities, right-only exclusive entities, and shared evidence with provenance and NATO grades. Honour the global TLP ceiling. Pivot to Dossier 360, Graph Canvas, or Cross-Case Bridge. Export the already-redacted comparison report as JSON, CSV, or Markdown. The studio is read-only.

In the embedded SPA, open **Release Gate** (`g -`, Left Rail, or Command Palette) for the Case Executive Readiness & Release Gate Studio. The executive banner shows `READY` / `READY WITH WARNINGS` / `BLOCKED`, a 0–100 readiness gauge, a target TLP release-ceiling selector, and a Strict Mode toggle (`GET …/readiness/studio`). The redaction-impact strip reports included vs redacted entities, relationships, evidence, and assertions at the target ceiling. The 8-gate governance matrix filters by `all` / `block` / `warn` / `pass`, expands affected items, and pivots to Audit Chain, Assertions, AI Review, Evidence Vault, Ontology Health, ACH, Lineage, or Custody & Release. Honour the global TLP ceiling plus `as_of` / `known_at`. Export the already-redacted pre-release readiness certificate as JSON, CSV, or Markdown. The studio is read-only.

In the embedded SPA, open **Assertions** (`g 0`, Left Rail, or Command Palette) for the Property Assertions & Conflict Resolution Studio. The KPI bar shows total visible assertions, active conflicts, high-severity conflicts, AI-vs-Collected conflicts, and affected entities (`GET …/assertions/studio`). Filter by severity, conflict kind, entity kind, provenance, attribute key, include-resolved, and search. Selecting a queue row opens a side-by-side candidate comparison with provenance badges, NATO grades, confidence, evidence count, validity windows, and an advisory-only recommended winner. Resolution requires a dry-run preview, a non-empty analyst rationale, and an audited apply (`POST …/assertions/resolve`). Confirm winner inserts an `ANL` assertion and never relabels `AI` as `COL`. Pivot to Dossier 360, Evidence Vault, or Graph Canvas. Export the already-redacted conflict report as JSON, CSV, or Markdown.

In the embedded SPA, open **Evidence Vault** (`g 9`, Left Rail, or Command Palette) for the Evidence Vault & Forensic Artifact Explorer Studio. The KPI bar shows total visible artifacts, SHA-256 hashed percentage, duplicate hash clusters, NATO-graded percentage, unlinked orphans, and stale artifacts. Click a NATO reliability row or source pill to filter the vault table (`GET …/evidence/studio`). Filter by search text, provenance pills (`COL`/`EXT`/`ANL`/`AI`), forensic flags, and `stale_days`. Selecting an artifact opens a fenced detail drawer with the full digest, plain-text excerpt, and one-click pivots to Inspector, Dossier 360, or Lineage. Honour the global TLP ceiling plus `as_of` / `known_at`. Export the already-redacted custody manifest as JSON, CSV, or Markdown. The studio is read-only.

In the embedded SPA, open **Lineage** (`g y`, Left Rail, or Command Palette) for the Data Lineage & Source Reliability Studio. The Provenance DAG traces `Source/Collector -> Evidence -> Claims`, the Admiralty tab shows the 6×6 `A–F × 1–6` matrix and source concentration, and Vulnerability triage flags Single-Source and AI-Only claims before release (`GET …/lineage/studio`). Focus Selected Entity follows the split-pane selection. Export the report as JSON or CSV. The studio is read-only and honours the global TLP ceiling plus `as_of` / `known_at`.

In the embedded SPA, open **Saved Views** (`g w`, Left Rail, or Command Palette) for the Saved Views, Analytical Workspaces & Investigation Bookmarks Studio. The library lists V14 views and Graph Canvas lenses with TLP-safe live match counts, provenance mix, and validation status. **Preview Matches** evaluates the selected view read-only under the active ceiling (`GET …/views/studio`, `POST …/views/{id}/preview`). Create/Edit requires an explicit confirm and writes a hash-chained audit row. Export the visible library as JSON or CSV. Existing OQL Studio saved-view CRUD is unchanged.

In the embedded SPA, open **Query Builder** (`g j`, Left Rail, or Command Palette) for the Visual Ontology Query Builder & Facet Explorer Studio. Toggle target, kind, provenance, TLP, confidence, value, and predicate chips; the left rail and facet bars stay in sync. The live strip shows the deterministically compiled canonical OQL (`POST …/query-builder/run`) with **Copy OQL**, **Open in OQL Studio**, and **Save as View** (explicit confirm; `POST …/views`). Facet histograms and the matched-object table honour the global TLP ceiling plus `as_of` / `known_at`. Entity confidence is the highest visible incident-link score, so the confidence slider and **High-Confidence Collected Entities** recipe drop unrated objects. Export the current result as JSON or CSV. Execution is read-only.

In the embedded SPA, open **OQL Studio** (`g q`, Left Rail, or Command Palette). The Interactive OQL Query & Live Graph-Highlight Studio composes queries with starter templates and field/operator chips, applies optional TLP ceiling + `as_of`, runs against `POST …/oql`, manages V14 Saved Views (name + description), exports deterministic CSV/JSON, and deep-links matches into Graph Workbench (**Inspect** / **Open in Graph** / **Highlight All in Graph**). Execution is strictly passive — no network probes, no shell, no silent AI writeback. Recent query history is session-scoped React state only (never `localStorage`). Graph-lens SavedView envelopes remain owned by Graph Workbench and are filtered out of the OQL rail.

In the terminal workbench, press `o` (or palette **OQL query**) to open the interactive OQL bar. Type a query and press Enter; parse/validation errors stay inline without closing the bar. Tab cycles query → matches → saved views; Enter on a match focuses Graph. Press `p` for the cross-case pivot panel on the selected entity (or case-wide overlaps); above-ceiling cases never appear under the active marking ceiling.

### Per-case ontology schemas

Optional, versioned object/link type definitions for one investigation (Gotham/Foundry style). Declare required properties, typed property values (`string`, `integer`, `float`, `boolean`, `timestamp`, `uri`, `enum`), link endpoint constraints, self-loop policy, and outgoing cardinality. Modes are `advisory` (default) and `strict_links` (also flags undeclared relationship kinds). Validation is an explicit audit: it never silently drops collected facts. Compose `--as-of` / `--known-at` and `--max-marking` the same way as OQL so above-ceiling ids/values never appear in the report.

```bash
bastion schema set "Example Corp" --file schema.json
bastion schema show "Example Corp" --json
bastion schema validate "Example Corp" --max-marking tlp:green --strict-exit
bastion schema clear "Example Corp"
```

A shared `--data-dir` plus roles is optional. Empty membership is single-user owner. Conflict policy is last-write-wins with audit. Threat model and handoff: [collaboration.md](collaboration.md). Configure `[identity]` so audit rows name the operator.

### Safe merge practices

- Merge only when you would treat the records as one thing in a report. Same host (`example.com` domain + hostname) is a typical yes. A domain and an unrelated URL that happens to share a string is a no.
- Prefer the more specific or already-cited object as the winner (the highlighted marked row). The winner keeps its kind and value.
- Read the confirm text. Esc cancels. Nothing merges until you confirm.
- After merge, open Object View and check constituents, sources, and links. Both sides' citations must still be there.
- Unresolve (palette **Unresolve entity**, then `y`) if the bag was wrong. Constituents return; property writes from that bag are undone. SQLite rows are not deleted, so `bastion doctor` should stay clean.
- Do not accept an agent `PROPOSE_RESOLVE` without checking the entity ids. AI only proposes.
- Suggestions (palette **Resolution suggestions**) are scored multi-signal hints: same canonical email/domain/IP/repo URL, username↔profile URL, normalized Person/Organization names, shared high-selectivity identifiers (email/phone/lei/…), and shared non-hub neighbors. Same pair matching several rules yields one suggestion with combined evidence. Certificates stay linked to hosts by graph edges and are never merge suggestions; Person↔Organization is never suggested. `bastion resolve reject` persists a not-same decision and suppresses that pair for every rule. They never auto-merge.

### Keys

- **Entities:** `Space` marks or unmarks. `m` proposes a merge of the marked set (the highlighted marked row is the canonical). The proposal lands in **Review**. `Shift+A` then `y` writes; Enter never writes.
- Palette: **Merge selected entities**, **Unresolve entity**, **Resolution suggestions**. Unresolve opens a y-confirm overlay. Scored suggestions land in Review.

Timeline events `entities_resolved` and `entities_unresolved` record the actor and constituent ids.

## Collectors

A collector takes one target and returns sources, entities, relationships, timeline events, and artifacts. It does not write the database itself. The workbench or the `collect` command applies the batch in one transaction.

Press `c` or run `bastion collect` without `--collector` to run the **default** set. Ask for one collector by id from the palette when you want a narrower pass.

| Id | Accepts | In the default set | What it records |
| --- | --- | --- | --- |
| `dns` | domain, email | yes | Address, mail, nameserver, TXT, CAA, and related records. Also resolves `www.<domain>` when `check_www` is true. Diagnostics for mail policy and DNSSEC. |
| `rdap` | domain, ip, asn | yes | Registrar, dates, nameservers, and network owner, via the IANA RDAP bootstrap (cached for 7 days). |
| `http` | domain, url | yes | Status, redirect chain, headers, page metadata, links, header diagnostics, `robots.txt` and sitemap discovery, and `security.txt`. |
| `tls` | domain, url | yes | Certificate chain, subject alternative names, issuer, protocol, cipher, and validity diagnostics. Validated against the Mozilla root store. |
| `ct` | domain, email | yes | Names, issuers, and validity dates from the public crt.sh certificate transparency search. |
| `ip` | ip | yes | Reverse DNS, origin ASN, prefix, and registry country, using Team Cymru's public DNS interface. |
| `repository` | repository | yes, if `git` is on `PATH` | Remotes, commits, contributors, and referenced hosts. `gh` is used for GitHub metadata when it is installed. Clones are shallow and stored inside the investigation. |
| `file` | file | yes | SHA-256, MIME type, and timestamps. ExifTool metadata when `exiftool` is installed. |
| `email` | email | yes | Hosted domain, local-part username, `hosted_on` / `associated_with`. No invented website URL. No network. |
| `username` | username | yes | Public profile URL checks (GitHub, GitLab, Codeberg, Reddit, Hacker News, Keybase). 2xx responses become `associated_with`; 3xx is not a hit. |
| `subdomain` | domain | yes | Passive expansion (common prefixes plus optional `subfinder` / `amass -passive`) with `subdomain_of` / `resolves_to` under `max_subdomains`. |

When RDAP is missing or thin, the RDAP collector merges a structured WHOIS parse if `whois` is installed.

So:

| Target | Default collectors |
| --- | --- |
| Domain | `dns`, `rdap`, `http`, `tls`, `ct`, `subdomain` |
| Email | `dns`, `ct`, `email` |
| IP address | `rdap`, `ip` |
| URL | `http`, `tls` |
| ASN | `rdap` |
| Repository | `repository` |
| File | `file` |
| Username | `username` |

```bash
bastion collect example.com                         # guesses "domain"
bastion collect domain example.com --collector dns
bastion collect url https://example.com/about --collector http
bastion collect ip 192.0.2.15
bastion collect repository https://github.com/owner/project
bastion collect file ./evidence.pdf
bastion collect email alice@example.com --collector email
bastion collect username octocat
```

When `--investigation` names a case that does not exist, `collect` creates it. When the name is a UUID that does not exist, `collect` stops and tells you to run `bastion list`. With no `--investigation`, `collect` writes into the most recently updated case, or creates one named after the target when you have none.

HTTP follows redirects itself so the chain is recorded. A redirect from a public address to a private or loopback address is refused unless `network.allow_private_redirects` is true. Response bodies are capped (`network.max_body_bytes`, default 5 MiB).

The repository collector runs `git` with an empty credential helper. It does not try to reach private repositories by borrowing your credentials.

Warnings (a single DNS query timed out, `robots.txt` returned an error) are attached to the job and printed by `collect`. They do not discard the rest of the batch.

Sidecars that print Evidence Batch JSON are `[[collectors.external]]`. Optional URLScan / OTX wrappers are `[[collectors.api]]`; they stay off until enabled and are never in the default collector set. See [connectors.md](connectors.md).

## Ingest

`bastion ingest` (workbench: palette **Ingest file**) parses a STIX 2.1 bundle, a MISP event, a CSV/JSON observable list, or an Evidence Batch file and applies it through the same transaction as a collector. Every imported source and finding is provenance `external`. A batch cannot claim `agent` provenance or clear collected diagnostics with `resolved_findings`. Identical re-ingest is idempotent.

**STIX 2.1 Indicator Studio (embedded UI)** — Rail **STIX Studio** (`g x`) opens export preview with a TLP ceiling, indicator table (Inspect / Open in Graph), JSON bundle download, and RFC 4180 CSV. The import tab dry-runs a local bundle (`zero_writeback: true`), shows EXT candidates, preserved TLP, potential duplicates (never auto-merged), and skipped types, then commits only after **Commit to Investigation (EXT Provenance)**.

**Cases & Archives Studio (embedded UI)** — Rail **Cases & Archives** (`g f`) opens the portfolio doctor (schema V17 / Format 5, FTS5, audit-chain health), searchable case table with **Activate Case** and inline **Create New Case**, TLP-redacted Format 5 export preview + download, and archive import that dry-runs first (`zero_writeback: true`) then commits only into a **new** case after **Confirm Import into New Case**. Import never overwrites an existing investigation.

**Portfolio Operations Studio (embedded UI)** — Rail **Portfolio** (`g u`) opens the store-wide operations matrix: KPI ribbon (visible cases + redacted badge, entities and bridges, pending AI backlog, active alerts, audit-chain integrity), sortable case table with provenance mix and pressure bands, N×N cross-case overlap heatmap, shared-entity hotspots, and TLP / governance posture. The studio honors the global TLP ceiling, works in the split-pane workbench, and exports the current filtered matrix as offline JSON or CSV. Pressure score = `active_alerts*5 + pending_proposals*3 + resolution_candidates*2 + 25` when the SHA-256 audit chain is broken (`critical` ≥ 25 or broken chain; `elevated` ≥ 10; otherwise `nominal`).

```bash
bastion ingest tests/fixtures/ingest/stix-bundle.json --format stix --investigation "Example Corp"
bastion ingest tests/fixtures/ingest/misp-event.json --format misp
bastion ingest tests/fixtures/ingest/observables.csv --format csv
bastion ingest tests/fixtures/ingest/events-batch.json --format batch
```

`--format` is guessed from the file name when omitted. `--map kind=type,value=indicator` and `--kind domain` cover bulk CSV/JSON. Esc on the ingest form restores the entity selection; Ctrl+S applies and keeps that selection (canonical id after a merge). An empty path or a parse error leaves the form open. Caps, encoding, and the sidecar protocol: [connectors.md](connectors.md).

The in-repo sidecar example is [`examples/connectors/hello-batch/`](../examples/connectors/hello-batch/).

## Playbooks

A playbook is a YAML document: a seed object type plus ordered steps (`collect`, `search_around`, `run_tool`, `assert_finding_template`, `propose_resolve`). Collect and tool steps run; Search Around is a graph query; finding templates and merges become **pending proposals**. Nothing from a template is written until you accept it.

In the embedded SPA, open **Playbooks** on the Left Rail (or Command Palette). The Passive Playbook Studio lists the catalog (`GET /v1/playbooks`), dry-runs a plan against case entities (`POST …/playbooks/{id}/plan`), and shows collection history (`GET …/playbooks/runs`). HTTP execution is dry-run only — use the CLI/TUI for live passive collection.

**AI Proposal Review Studio (embedded UI)** — Rail **AI Review** (`g p`) opens the HITL queue over `GET /v1/investigations/{id}/proposals/studio`. Triage filters by status, kind, confidence, and text; the inspector shows the current case state versus the proposed write, supporting evidence, and Inspect Entity / Open in Graph deep links. Batch approve or reject requires an explicit confirm plus rationale (`POST …/proposals/batch-decide`). Studio reads never write SQLite; approved AI findings keep `AI` provenance. The TLP ceiling withholds above-marking cards without leaking hidden names.

From the workbench, open the palette and run **Run playbook**. Left/Right cycles bundled ids (`domain-infra`, `mail-policy`, `cert-estate`, `repo-surface`). Mode `run` / `dry-run`. Esc closes the form and leaves the entity selection in place. Ctrl+S on dry-run shows the plan as text; Ctrl+S on run queues a job you can cancel from the palette (**Cancel Running Job**). Palette **Playbook prompt** seeds the agent question with suggested Actions — the agent still only proposes. Palette **Watch playbook** re-runs collect steps (`dry-run` / `once`) and opens proposals in Review on changes.

From the shell:

```bash
bastion playbook list
bastion playbook validate domain-infra
bastion playbook run domain-infra --investigation "Example Corp" --target example.com
bastion playbook run domain-infra --investigation "Example Corp" --target example.com --dry-run
bastion watch playbook --playbook domain-infra --investigation "Example Corp" --target example.com --dry-run
bastion watch playbook --playbook domain-infra --investigation "Example Corp" --target example.com --once
bastion watch playbook --playbook domain-infra --investigation "Example Corp" --interval 3600
```

`--dry-run` prints planned Actions and applies nothing. It does not create an investigation or investigation directories; the case must already exist. `--once` runs one watch pass. `--interval` loops until Ctrl+C (cancellation is observed during a pass). Collect batches apply in **one SQLite transaction** after the steps finish; a cancelled or failed collect applies nothing.

Built-in collectors stay **passive-only**. Tools marked `active` are refused. Nested playbooks are refused. Untrusted YAML cannot set provenance or clear collected findings. Caps, the YAML schema, and the bundled files: [playbooks.md](playbooks.md).

## Passive watchlists

Declarative rules evaluate local case data only. Evaluation never runs collectors, never shells out, never auto-merges entities, and never silently changes collected facts. Fired alerts are `Provenance::Analytical` (`ANL`) with deterministic fingerprints so a second `evaluate` does not spam duplicates.

In the embedded UI, **Governance → Watchlists & Alerts** is the Passive Watchlist & Alert Triage Studio (`web/src/features/watches/`): KPI strip, priority triage queue, rule builder with enable/disable, and one-click evaluate. Mission Control case cards with triggered watches deep-link straight into that tab.

```bash
bastion watch add --name "domains" --severity medium --oql 'kind = domain' --min 1 --case "Example Corp"
bastion watch add --name "bridges" --severity high --bridges --min 1 --case "Example Corp"
bastion watch add --name "cycles" --severity low --cycles --max-len 5 --min 1 --case "Example Corp"
bastion watch add --name "schema gaps" --severity medium --schema-violations --min 1 --case "Example Corp"
bastion watch add --name "cross-case" --severity high --cross-case-pivot --min 1 --max-marking tlp:green --case "Example Corp"
bastion watch list --case "Example Corp" --json
bastion watch evaluate --case "Example Corp" --json
bastion watch evaluate --auto-resolve --case "Example Corp"   # optional; default leaves open alerts for human triage
bastion alerts list --status open --case "Example Corp" --json
bastion alerts triage <alert-id> --status acknowledged --note "looking" --case "Example Corp"
bastion watch remove <rule-id> --case "Example Corp"
```

Optional `--max-marking` on a rule is a ceiling for that evaluation (defaults to the investigation marking). Above-ceiling entities and other cases never leak into alert payloads.

## Diagnostics

Diagnostics read published records. Each reading is `present`, `missing`, or `review`.

- `present` clears an earlier gap finding for that check.
- `missing` and `review` are stored as collected findings (`COL`), with high confidence for a missing record and medium confidence for one that needs review.

| Area | Always recorded | Recorded when the record is published |
| --- | --- | --- |
| DNS | MX, SPF, DMARC, and DNSSEC (a missing DS is `review`) | MTA-STS, TLS-RPT, BIMI, and CAA |
| HTTP headers | HTTPS, HSTS, Content-Security-Policy, `X-Content-Type-Options`, and framing (`X-Frame-Options` or CSP `frame-ancestors`) | |
| `security.txt` | A missing file on an HTTPS URL (HTML responses count as absent) | Contact and Expires. A missing Contact, a missing Expires, or an Expires date in the past is `review` |
| TLS | Trust against the Mozilla root store, and expiry. Expiry is `review` when the certificate is expired or inside 14 days of `notAfter` | |

`security.txt` is fetched from `/.well-known/security.txt` and then `/security.txt` (RFC 9116).

These readings describe what the name publishes. Gap and review readings are collected findings, with the source that produced them. A later collection that finds the check `present` clears the earlier gap.

## External tools

Built-in programs are offered only when they are on `PATH`. Open the Tools screen or run `bastion doctor` to see what was found.

| Tool | Program | Used on |
| --- | --- | --- |
| `whois` | whois | domain, ip, asn |
| `dig` | dig | domain |
| `dig-ptr` | dig | ip |
| `host` | host | domain, ip |
| `nslookup` | nslookup | domain, ip |
| `curl-headers` | curl | domain, url |
| `openssl-cert` | openssl | domain, url |
| `exiftool` | exiftool | file |
| `git-ls-remote` | git | repository |
| `gh-repo` | gh | repository |
| `subfinder` | subfinder | domain |
| `amass` | amass | domain (`enum -passive`) |

The repository and file collectors call `git`, `gh`, and `exiftool` directly when they need them. Subdomain expansion calls `subfinder` and `amass` when they are installed. The Tools screen also lists utilities that are useful to know about (`jq`, `rg`, `fd`, `wget`, `curl`, `openssl`).

Hide a built-in tool with `tools.disabled`. Add your own under `[[tools.custom]]`. Arguments are an argv template, never a shell command. Placeholders are substituted inside a single argument:

`{target}` `{domain}` `{host}` `{ip}` `{url}` `{email}` `{username}` `{repo}` `{file}` `{asn}`

```toml
[[tools.custom]]
name = "subfinder"
program = "subfinder"
args = ["-silent", "-d", "{domain}"]
accepts = ["domain"]
description = "Passive subdomain discovery"
timeout_seconds = 120
parser = "hostnames"     # text, json, lines, hostnames, ips, or urls
activity = "passive"
```

`activity` must be `passive`. An entry marked `active` is refused and shown as a configuration problem on the Tools screen. Values that look like common secrets are redacted in job output and logs. Redaction is best-effort: prefer not to put tokens in argument lists.

Output parsers:

| Parser | Result |
| --- | --- |
| `text` | The whole output, kept as text |
| `json` | Parsed as JSON when it is valid |
| `lines` | One record per line |
| `hostnames` | Hostnames extracted from the output |
| `ips` | IP addresses extracted from the output |
| `urls` | URLs extracted from the output |

## Asking an agent

bastion does not ship a model and does not call a provider API. It runs a local CLI you install yourself.

| Profile id | Program | How it is launched |
| --- | --- | --- |
| `claude` (default) | `claude` | `claude -p` with stream-json output, `--tools ""`, and the context pack on stdin |
| `codex` | `codex` | `codex exec --json` in a read-only sandbox, prompt on stdin |
| anything else | whatever you set | A generic command, with adapter `text`, `claude`, or `codex` |

`--tools ""` on Claude Code disables that CLI's built-in tools, so text inside a web page cannot make the agent run commands or read files. Codex is launched with `--sandbox read-only`.

Press `a`, type a question, and press `Ctrl+S`. Bastion writes a context pack that includes the investigation, the page you are on, related entities, findings, and sources. Untrusted material (HTTP bodies, DNS TXT, tool output, repository text) is sanitized for the terminal and wrapped like this:

```text
<<<UNTRUSTED source=S-12 nonce=…>>>
…collected text…
<<<END UNTRUSTED nonce=…>>>
```

The nonce is random per request, and fence-like text inside the material is neutralized, so the collected text cannot close the fence early. Trusted instructions travel separately, as the system prompt, when the agent profile supports it. The exact pack is saved under `investigations/<uuid>/agent/` before the process starts.

Earlier turns of the same thread are included, up to `agent.history_turns` (default 4). The pack is truncated to `agent.max_context_bytes` (default 200 KiB).

If the agent wants Bastion to change the case, it appends a fenced JSON block. Bastion stores those as proposals and opens them in **Review** (`5`). Nothing is written until you accept with `Shift+A` then `y`. Enter, `a`, and `y` alone never write. A citation that points at a missing source blocks accept.

````text
```os-int-actions
[
  {"action":"ADD_FINDING","title":"Apex redirects to www","details":"…","confidence":"high","sources":["S-1"]},
  {"action":"ADD_NOTE","body":"…"},
  {"action":"CREATE_PAGE","title":"www.example.com","page_type":"domain","target":"www.example.com"},
  {"action":"LINK_ENTITY","from":"E-1","to":"E-4","relation":"resolves_to","sources":["S-1"]},
  {"action":"RUN_COLLECTOR","collector":"dns","target":"www.example.com"},
  {"action":"GENERATE_REPORT","format":"markdown"},
  {"action":"RUN_PLAYBOOK","playbook":"domain-infra"},
  {"action":"ASSERT_FINDING_TEMPLATE","title":"Review domain infrastructure","details":"…"}
]
```
````

Accepted findings keep provenance `agent` and the ◆ glyph permanently.

Switch profiles from the palette (**Configure Agent**), or in `config.toml`:

```toml
[agent]
active = "codex"
timeout_seconds = 600

[agents.opencode]
name = "opencode"
program = "opencode"
args = ["run", "{prompt}"]
adapter = "text"          # text, claude, or codex
input = "argument"        # stdin, argument, or file
working_directory = "investigation"
```

Placeholders inside agent arguments: `{prompt}`, `{prompt_file}`, `{instructions}`, `{question}`, `{workdir}`. They are substituted inside individual arguments and are never re-split through a shell.

If the program is missing, palette **Agent History** / **Configure Agent** explains that, and collection continues to work. Point `active` at a program that is installed, or set `program` under `[agent]` to override the selected profile.

## Reports, export, and import

From the palette, choose **Generate Report**. From the shell:

```bash
bastion report "Example Corp"                      # Markdown, path printed
bastion report "Example Corp" --format json
bastion report "Example Corp" -o ./example-corp.md
bastion report "Example Corp" --max-marking tlp-green -o ./green.md   # Redaction Notice + stripped higher TLP
```

A Markdown report includes the description as an executive summary, scope (pages), diagnostics, findings with provenance and source ids, entities, infrastructure relationships, observation changes, the timeline, and an evidence section. With `--max-marking`, a **Redaction Notice** lists the release ceiling and redacted counts by record type. The report states that AI-written analysis is unverified inference.

JSON is the same investigation rendered for another program to read.

The embedded UI **Investigator Notebook Studio** (rail **Notebook**, `g h`) lets analysts author structured narratives with live ontology citations (`[[entity:<id>]]`, `[[evidence:<id>]]`, `[[hypothesis:<id>]]`, `[[link:<id>]]`). `POST /v1/investigations/{id}/notebook/preview` resolves those tokens under the global TLP ceiling and optional `as_of` / `known_at`, showing provenance badges (`COL`/`EXT`/`ANL`/`AI`) and NATO Admiralty codes. Citations above the ceiling render as `[REDACTED: exceeds <TLP> ceiling]` and never leak the hidden title or value. `POST …/notebook/export` writes deterministic Markdown, self-contained HTML, or JSON, returns a SHA-256 digest, and appends a hash-chained `notebook_export` audit row. Preview is read-only; export never stores the raw notebook body in the audit log.

Export writes a directory you can copy, archive, or hand to someone else:

```bash
bastion export "Example Corp" -o ./example-corp
bastion export "Example Corp" --max-marking tlp-green -o ./example-corp-green   # marking-ceiling release
bastion import ./example-corp
bastion import ./example-corp --rename
```

The directory contains `investigation.osint.json` (format `os-int-investigation`, version 5) plus a `files/` tree of the investigation's snapshots, notes artifacts, and reports. Paths inside the manifest are relative. Export and import skip symbolic links in that tree instead of following them. Version-1–4 archives still import (empty `data.resolutions` / `data.events` / `data.audit` / `data.property_assertions`; unmarked; ≤4 synthesizes assertions from `entities.fields`). Import refuses an archive whose investigation id already exists, unless you pass `--rename`, which assigns a new investigation id, remaps every record UUID (including resolution bags, Events, audit rows, and property assertions), and copies the files under the new id. `--format geojson` writes a FeatureCollection instead of an archive. `--format stix` writes a STIX 2.1 bundle (see [connectors.md](connectors.md#stix-21)). `--format graphml` writes GraphML 1.0 for Gephi/Maltego. `--format csv` writes `nodes.csv` + `edges.csv` into a directory; `csv-nodes` / `csv-edges` write a single file. `--format html` writes a self-contained offline dossier (inline CSS only; no CDNs). Interoperability formats share a pre-export pipeline: optional `--as-of` / `--known-at`, optional `--max-marking`, absorbed-entity exclusion, deterministic ordering, and centrality/community enrichment. The JSON fields, ingest batch, and version-bump rules are in [Ontology Exchange Format](ontology-exchange.md). Collaboration and the audit slice: [collaboration.md](collaboration.md).

## HTTP API and scriptable CLI

`bastion serve` binds **`127.0.0.1:8743`** by default and requires a Bearer token for `/v1/…` routes. A non-loopback bind is refused unless you pass `--allow-non-loopback`. It serves Object View JSON, the embedded web UI at `/`, and accepts Action **proposals** only. Details: [api.md](api.md). Scale limits: [scale.md](scale.md).

`bastion ui` launches the same stack on **`127.0.0.1:8787`** with the Gotham-grade SPA selected for interactive use (`--case` pre-selects an investigation; `--no-open` skips the browser).

For a case that lights **every** Gotham workbench (geo arcs, link prediction, ACH, snapshots, watches, pending proposals), import the additive showcase fixture (the Example Corp demo stays unchanged):

```bash
bastion import examples/gotham-showcase
bastion doctor
bastion graph predict "Gotham Showcase"
bastion ui --case "Gotham Showcase"
```

Walkthrough and rebuild notes: [`examples/gotham-showcase/README.md`](../examples/gotham-showcase/README.md).

```bash
bastion get "Example Corp" E-1
bastion objects "Example Corp" --kind domain
bastion entity assertions "Example Corp" E-1
bastion entity assertions "Example Corp" E-1 --history --json
bastion entity conflicts "Example Corp" E-1
bastion search-around "Example Corp" example.com --hops 2
bastion search "Example Corp" example.com
bastion resolve suggest "Example Corp"
bastion resolve merge "Example Corp" E-1 E-2 --dry-run
bastion serve --token "$OS_INT_API_TOKEN"
bastion ui --case "Example Corp" --no-open
```

Common TUI mutations (add a finding, set a marking) stay under **50 ms** after the case is loaded, including at ~100k objects. Opening a large case still loads the full snapshot once.

Without `-o`, export uses `<sanitized-name>-<uuid>` in the current directory.

## Command-line reference

```text
bastion [OPTIONS] [COMMAND]
```

| Option | Environment | Effect |
| --- | --- | --- |
| `--config <file>` | `OS_INT_CONFIG` | Config file to read or create |
| `--data-dir <dir>` | `OS_INT_DATA_DIR` | Data directory |
| `--debug` | `RUST_LOG` | Debug-level tracing in the log file |
| `--plain` | `OS_INT_PLAIN` | ASCII glyphs, no colour, linear layout, and `ui.motion = off` (screen readers, pipes, `TERM=dumb`) |
| `--json` | | Machine-readable output for list commands |
| `--yes` | | Confirm a write without a prompt. Required when stdin is not a TTY |
| `--version`, `--help` | | Version and command help |

| Command | Purpose |
| --- | --- |
| *(none)* | Open the workbench on the last investigation, or the welcome screen |
| `open <name>` | Open that investigation in the workbench |
| `new <name> [--description <text>]` | Create an investigation and open it |
| `list` | Print investigations and counts |
| `collect <kind> [target]` | Run collectors. `<kind>` may be a target value to guess from |
| `collect --investigation <name>` | Case to write into. Created when the name is new |
| `collect --collector <id>` | Run one collector instead of the defaults |
| `ingest <path> [--format stix\|misp\|csv\|json\|batch]` | Import a file into a case. `--kind` / the Kind form field must be a built-in entity kind |
| `playbook list` | Print bundled playbooks (`--json` supported) |
| `playbook validate <id-or-file>` | Parse YAML without writing |
| `playbook run <id-or-file> --investigation <name> --target <seed>` | Run a playbook (`--dry-run` plans only) |
| `watch playbook --playbook <id-or-file> --investigation <name>` | Re-run collect steps (`--dry-run`, `--once`, `--interval`) |
| `watch add\|list\|remove\|evaluate` | Declarative passive watch rules (OQL / schema / bridges / cycles / cross-case pivot) |
| `alerts list\|triage` | List or triage analytical alerts (`open` / `acknowledged` / `dismissed` / `resolved`) |
| `report <name> [--format markdown\|json] [-o <file>] [--max-marking TLP]` | Write a report (optional marking ceiling + Redaction Notice) |
| `export <name> [-o <path>] [--format archive\|geojson\|stix\|graphml\|csv\|csv-nodes\|csv-edges\|html] [--max-marking TLP] [--as-of RFC3339] [--known-at RFC3339]` | Write a portable directory, GeoJSON, STIX 2.1, GraphML, CSV graph views, or offline HTML dossier. Optional marking ceiling and bi-temporal as-of (interop formats). `-o -` writes a single-file format to stdout. Archive copy skips symbolic links |
| `geojson <name> [-o <file>]` | Write a GeoJSON FeatureCollection |
| `cooccur <name> [--window <hours>]` | Print pairs that share an Event, source, or time window (`--json` supported) |
| `pivot lookup <value> [--kind …] [--max-marking …]` | Find a normalized entity value across all cases (`--json` supported). Marking ceiling never leaks above-ceiling cases or entities |
| `pivot overlaps [--case …] [--kind …] [--min-cases N] [--limit N] [--max-marking …]` | Shared entity keys across cases (default `min_cases=2`; `--json` supported) |
| `diff <name> (--from/--to \| --base-source/--head-source \| --collector --latest) [--max-marking …] [--json] [--markdown]` | Passive collector snapshot delta (appeared/disappeared/changed; marking-ceiling safe) |
| `get <name> <ref>` | Object View JSON for `E-n` / `P-n` |
| `objects <name> [--kind domain]` | Visible entities as JSON. Unknown `--kind` values are errors, not an empty list |
| `entity assertions <name> <entity> [--history] [--json]` | Per-property assertions (provenance, confidence, history) |
| `entity conflicts <name> <entity> [--json]` | Unresolved competing property values on an entity (post-merge) |
| `search-around <name> <seed> [--hops 2]` | Search Around JSON. `<seed>` is `E-n`, a UUID, or a unique entity value |
| `graph path <name> <from> <to> [--directed] [--max-hops N] [--max-paths N]` | Shortest simple paths (`--json` supported) |
| `graph common <name> <left> <right>` | Common neighbors with Jaccard / Adamic–Adar (`--json` supported) |
| `graph predict <name> [--entity …] [--min-common N] [--limit N]` | Missing-edge link prediction leads (`--json` supported; never auto-links) |
| `graph components <name> [--min-size N]` | Weakly connected components (`--json` supported) |
| `graph bridges <name>` | Bridges and articulation points (`--json` supported) |
| `graph centrality <name> [--top N] [--directed] [--max-marking …]` | PageRank / betweenness / k-core (`--json` supported) |
| `graph communities <name> [--min-size N] [--max-marking …]` | Label Propagation communities (`--json` supported) |
| `graph motifs <name> [--min-star-degree N] [--min-shared-pivots N] [--limit N] [--max-marking …]` | Triangles / stars / shared-pivot bicliques (`--json` supported) |
| `graph cycles <name> [--directed\|--undirected] [--max-len N] [--limit N] [--max-marking …]` | Bounded simple cycles (`--json` supported) |
| `graph ego-diff <name> <entity> --from … --to … [--depth N] [--as-of-axis …] [--max-marking …]` | Bi-temporal ego-network diff (`--json` supported) |
| `graph pattern-of-life <name> [--entity …] [--tz-offset …] [--bucket-secs …] [--z-threshold …] [--max-marking …]` | Cadence / quiet gaps / bursts (`--json` supported) |
| `graph co-occurrence <name> [--window-secs …] [--min-count …] [--limit …] [--max-marking …]` | Temporal co-occurrence leads (`--json` supported; never auto-links) |
| `oql <query> [--case …] [--as-of …] [--known-at …] [--max-marking …]` | Typed OQL over visible entities (`--json` supported) |
| `view save\|list\|run\|delete` | Persist and run named OQL views (stricter marking ceiling wins on run) |
| `schema show\|set\|clear\|validate` | Per-case ontology schema (object/link types) and conformance validation (`--strict-exit`, `--max-marking`, `--as-of`) |
| `search <name> <query> [--kind entity\|source\|finding\|note\|event] [--limit N] [--cursor …]` | Case-wide FTS5 search (JSON with `--json`) |
| `resolve suggest\|propose\|merge\|merges\|unmerge\|unresolve\|reject` | Suggestions include structured evidence; `propose` is pending; `merge [--dry-run]` / `reject` are analyst actions; `merges` lists the immutable ledger; `unmerge` safely reverses one ledger row |
| `serve [--bind 127.0.0.1:8743]` | Localhost ontology HTTP API + embedded UI at `/` |
| `ui [--bind 127.0.0.1:8787] [--case NAME] [--no-open]` | Launch embedded web UI (loopback) |
| `bench [--sizes 1000,10000,100000]` | Load/query timings for synthetic graphs |
| `import <path> [--rename]` | Import an export directory |
| `marking get\|set <name> [TLP:…]` | Show or set the case (or `--entity`) marking (`get` supports `--json`) |
| `team list\|add\|set-role\|remove` | Case members (`owner` / `analyst` / `reader`; `list` supports `--json`) |
| `audit list <name> [--kind …]` | Print the append-only audit log |
| `audit verify [<name>]` | Verify the SHA-256 audit hash chain (one case, or every case) |
| `release keygen --output <path> [--label …] [--force]` | Generate an Ed25519 signing keypair (private `0600` + `.pub`) |
| `release sign <path> --key <private> [--case …] [--max-marking …] [--output …]` | Sign a file or directory release; optional case audit anchoring |
| `release verify <path> --attestation <file> --public-key <pub\|hex> [--allow-extra-files]` | Offline custody verification (exit `1` when invalid) |
| `doctor` | Check the database (including audit hash chains), config, network, logs, and common programs (`--json` supported) |
| `config` | Print the resolved config, data, database, and log paths |
| `theme preview [name\|--all]` | Print cockpit role swatches, a sample strip, and colour-blind ΔE without opening the TUI |
| `case <name>` | Print the Case home dashboard (targets, glance, NEXT) |
| `review list <name>` | Print pending Review items. `--json` includes `short_ref`, `proposal_id`, and `kind` so `review accept` / `reject` can target a row |
| `review accept\|reject <name> <X-n>` | Decide a proposal by exact `X-n` short-ref or UUID. Requires `--yes` or an interactive `y` |
| `jobs <name>` | List jobs |
| `evidence <name>` | List findings and sources |
| `tools` | List tools. Active tools print as refused |

`collect` target kinds: `domain`, `ip`, `url`, `email`, `repository`, `file`, `username`, `asn`. Aliases such as `host`, `hostname`, `repo`, and `as` are accepted.

## Configuration

A commented file is written the first time Bastion runs. Every key is optional. Settings changed from the Settings screen are saved back to the same file; comments in that file are not preserved on save.

```toml
[ui]
# auto | dark | light | mono | phosphor | amber. auto picks dark/light from COLORFGBG.
# NO_COLOR forces Mono. Phosphor and Amber are opt-in; auto never selects them.
theme = "auto"
# auto | truecolor | 256 | 16 | none. Detection: COLORTERM, then TERM, then NO_COLOR.
color = "auto"
# ASCII glyphs (C X A *) instead of Unicode (● ◇ ✎ ◆).
ascii = false
# full | reduced | off. Motion only tells you about state. Idle holds no timer.
# --plain, OS_INT_PLAIN, NO_COLOR, and TERM=dumb force off.
motion = "full"
# Phosphor only: faint CRT scanline on alternate rows. Off by default. Never encodes data.
scanline = false
# editor = "nvim"

[agent]
active = "claude"
timeout_seconds = 600
max_context_bytes = 204800
history_turns = 4

# Inline profile. When program is set, it overrides `active`.
# name = "Claude Code"
# program = "claude"
# args = ["-p", "{prompt}"]
# adapter = "claude"
# input = "stdin"
# working_directory = "investigation"

[network]
# user_agent defaults to: os-int/<version> (+https://github.com/pjourney/osint-rat)
request_timeout_seconds = 20
connect_timeout_seconds = 10
max_body_bytes = 5242880
max_redirects = 10
# proxy = "socks5h://127.0.0.1:9050"
allow_private_redirects = false

[storage]
# data_dir = "~/osint-data"
max_file_import_bytes = 536870912

[collectors]
fetch_robots = true
check_www = true
max_concurrent_jobs = 4
repository_history_depth = 200
max_subdomains = 80
max_username_profiles = 8
max_ingest_bytes = 20971520
# geo_db_path = "/var/lib/os-int/city.json"

[tools]
# disabled = ["dig"]

[identity]
# user_id = "analyst"
# machine_name = "workstation"

# [api]
# bind = "127.0.0.1:8743"
# token = ""
```

| Key | Default | Meaning |
| --- | --- | --- |
| `ui.theme` | `auto` | `auto`, `dark`, `light`, `mono`, `phosphor`, or `amber`. `auto` picks Cockpit Dark or Light from `COLORFGBG`. `NO_COLOR` forces Mono |
| `ui.color` | `auto` | `auto`, `truecolor`, `256`, `16`, or `none`. Overrides COLORTERM / TERM / NO_COLOR detection |
| `ui.ascii` | `false` | ASCII glyph fallback |
| `ui.motion` | `full` | `full`, `reduced`, or `off`. `--plain`, screen-reader (`OS_INT_PLAIN`), `NO_COLOR`, and `TERM=dumb` force `off`. Slow SSH (more than 3 ticks behind) degrades to `reduced`. |
| `ui.scanline` | `false` | Phosphor CRT scanline on alternate rows. Off by default; never encodes data |
| `ui.editor` | unset | Long-form editor. Then `$VISUAL`, `$EDITOR`, `vi` |
| `agent.active` | `claude` | Profile id: `claude`, `codex`, or a key under `[agents]` |
| `agent.timeout_seconds` | `600` | Agent process timeout. `0` is warned about and would never time out. Values larger than `Duration` can represent are refused |
| `agent.max_context_bytes` | `204800` | Largest context pack sent with a question |
| `agent.history_turns` | `4` | Earlier turns of the same thread included with a follow-up |
| `agent.program` | unset | When set, this inline profile replaces `active` |
| `network.user_agent` | `bastion/<version> (+repo)` | HTTP User-Agent |
| `network.request_timeout_seconds` | `20` | HTTP request timeout |
| `network.connect_timeout_seconds` | `10` | HTTP connect timeout |
| `network.max_body_bytes` | `5242880` | Bytes kept from one HTTP body |
| `network.max_redirects` | `10` | Redirects followed for one HTTP fetch |
| `network.proxy` | unset | Proxy for HTTP(S) only. Example: `socks5h://127.0.0.1:9050`. DNS and TLS connect directly |
| `network.allow_private_redirects` | `false` | Allow a public URL to redirect to a private or loopback address |
| `storage.data_dir` | platform dir | Data directory, after flags and environment variables |
| `storage.max_file_import_bytes` | `536870912` | Largest evidence file that will be copied in (512 MiB) |
| `collectors.fetch_robots` | `true` | Fetch `/robots.txt` and discover sitemaps during HTTP collection |
| `collectors.check_www` | `true` | Also resolve `www.<domain>` during DNS collection |
| `collectors.max_concurrent_jobs` | `4` | How many background jobs run at once |
| `collectors.repository_history_depth` | `200` | Commits inspected for a repository |
| `collectors.max_subdomains` | `80` | Hostnames promoted during subdomain expansion |
| `collectors.max_username_profiles` | `8` | Public profile URL checks in the username pack |
| `collectors.max_ingest_bytes` | `20971520` | Largest STIX / MISP / CSV / batch file `bastion ingest` will read (20 MiB) |
| `collectors.geo_db_path` | unset | Optional local JSON or MMDB for IP coordinates. Missing files degrade; no network |
| `collectors.external` | empty | Sidecars that print Evidence Batch JSON. See [connectors.md](connectors.md) |
| `collectors.api` | empty | Optional URLScan / OTX wrappers. Off until enabled |
| `tools.disabled` | empty | Built-in tool names to hide |
| `tools.custom` | empty | Extra passive programs. See [External tools](#external-tools) |
| `identity.user_id` | `$USER` / `$USERNAME` / `local` | Actor written on audit rows |
| `identity.machine_name` | hostname / `unknown` | Machine written on audit rows |
| `api.bind` | `127.0.0.1:8743` | `bastion serve` listen address |
| `api.token` | empty | Bearer token; empty mints an ephemeral token at serve time |

Agent profile keys under `[agents.<id>]` or the inline `[agent]` profile:

| Key | Meaning |
| --- | --- |
| `name` | Label shown in the UI |
| `program` | Executable name or path |
| `args` | Argument vector with `{prompt}`-style placeholders |
| `adapter` | `claude` (stream-json), `codex` (`exec --json`), or `text` |
| `input` | `stdin` (default), `argument`, or `file` |
| `working_directory` | `investigation` (default), `current`, or an absolute path |
| `timeout_seconds` | Overrides the global agent timeout for this profile |
| `env` | Extra environment variables for the process |

bastion logs a warning at startup for an unknown theme, a timeout of `0`, or a custom tool missing `name` or `program`.

## Keyboard

| Key | Where | Action |
| --- | --- | --- |
| `q` | normal, overlays | Quit, or close the overlay |
| `Ctrl+C` | anywhere | Quit |
| `Esc` | normal | Back |
| `Esc` | overlays, editing, Review confirm | Close, cancel, or disarm |
| `Tab` / `Shift+Tab` / `h` `l` / arrows | normal | Move focus Rail ◀▶ Board ◀▶ Inspector |
| `j` `k` or `↑` `↓` | normal, lists | Move the selection |
| `PgUp` `PgDn` | normal | Move by 10 |
| `Enter` | normal | Open or drill in. **Never writes.** |
| `/` `Ctrl+F` | Entities, Evidence, Jobs, Tools | Filter the table: `kind:ip src:ct prov:ai sort:-seen` plus free text |
| `/` `Ctrl+F` | other views | Search the case |
| `Ctrl+K` `:` | normal | Command palette |
| `a` | normal | Ask the agent. Results land in Review |
| `n` | normal | New investigation, target, or finding |
| `e` | Inspector Notes / Case | Edit entity notes (Notes tab) or page notes in `$EDITOR` |
| `c` | normal | Collect on the selected target (passive collectors only) |
| `g` | normal | Open the selection in Graph (1 hop) |
| `s` | normal | Search Around (default 2 hops; merges on Graph) |
| `v` | normal | ACH matrix board (competing hypotheses; read-only) |
| `i` | normal | Graph intelligence (centrality / PoL / co-occurrence; read-only) |
| `o` | normal | Interactive OQL query bar and saved-views drawer |
| `p` | normal | Cross-case pivot panel (marking ceiling applied; read-only) |
| `u` `w` `d` | Intel | Centrality, Pattern-of-Life, Co-Occurrence sub-panes |
| `[` `]` | Intel | Cycle intelligence sub-panes |
| `t` | Evidence, Graph, Entities | Toggle the time lens |
| `+` `-` | Graph / time lens | More / fewer hops, or time bucket |
| `x` | Review | Reject the highlighted item |
| `x` | tables, Graph, Evidence, Entities | Clear the filter, dismiss the error panel, or clear the time lens |
| `Space` | Entities, Review | Mark a row |
| `m` | Entities | Propose merge of marked rows → Review |
| `z` | normal | Zoom the Board. Any key returns |
| `Enter` | Entities | Open Object View |
| `Enter` | Graph | Focus the selected node (never writes) |
| `?` | normal, overlays | Help (generated from the command registry) |
| `1` … `6` | normal | Case, Entities, Evidence, Graph, Review, Jobs |
| Palette `:theme` | normal | Cycle Dark / Light / Mono / Phosphor / Amber live. `y` saves to config, Esc reverts |
| Palette | normal | Ingest, playbook, tools, settings, audit, artifacts, nearby, unresolve, cancel job, doctor, open investigation, theme |
| `Shift+A` then `y` | Review | Arm, then accept. Shift is required (Caps Lock `A` does not arm). Any other key disarms. Enter never accepts. A missing citation blocks accept. |
| `y` | confirm | Confirm a write, including a palette command that writes. Enter never writes. |
| `Enter` | palette | Pick a command. Writes open a y-confirm and do not run until `y`. |
| `Ctrl+S` | editing | Submit the form or the agent question. Enter never writes. |
| `Left` `Right` | forms | Cycle a choice (page type, and similar fields) |

Inside a text field, letters insert text. They are not treated as commands until you leave the field.

### Embedded UI keyboard chords

In the Gotham SPA (`bastion ui`), the Left Rail groups every studio into six collapsible domains: **Command**, **Ontology & Identity**, **Graph & Spatial**, **Temporal & Detection**, **Analysis & Reporting**, and **Governance & Collection**. Type in **Filter studios…** to match a studio label or group name; `Esc` or the clear button restores the full rail. Press `g` then a second key within **1.2s** to jump workbenches. A subtle `g …` pill appears in the top bar while the chord is pending. Press `?` (Shift+/) for the full cheatsheet; `Esc` closes the cheatsheet or clears a pending chord. Chords never fire while focus is inside an `<input>`, `<textarea>`, `<select>`, or `contenteditable`, and they ignore `Cmd` / `Ctrl` / `Alt` (except `⌘K` / `Ctrl+K` for the command palette).

| Chord | Destination |
| --- | --- |
| `g o` | Overview |
| `g c` | Mission Control (multi-case operations portfolio) |
| `g u` | Portfolio Operations Studio (matrix · overlap · TLP posture) |
| `g t` | Triad (Graph · Map · Timeline) |
| `g g` | Graph Workbench |
| `g m` | Geo Map Studio |
| `g l` | Timeline |
| `g e` | Ontology / Entities |
| `g a` | ACH Studio (ACH Matrix & Admiralty Corroboration) |
| `g [` | ACH Hypothesis Sensitivity & What-If Scenario Simulator |
| `g q` | OQL Studio |
| `g j` | Visual Ontology Query Builder & Facet Explorer Studio |
| `g i` | Graph Intel / Pattern-of-Life |
| `g p` | AI Proposal Review Studio |
| `g r` | Entity Resolution & Conflict Triage Studio |
| `g s` | Snapshot Delta-Diffing Studio |
| `g k` | Passive Playbook & Collection Orchestration Studio |
| `g n` | Passive Collector & Sidecar Registry Studio |
| `g d` | Dossier Composer |
| `g b` | Briefing Studio |
| `g h` | Investigator Notebook Studio |
| `g v` | Governance / Watchlists / Audit |
| `g y` | Data Lineage & Source Reliability Studio |
| `g z` | Entity Dossier 360 & Relationship Deep-Dive Studio |
| `g 1` | Pathfinding & Chokepoint Studio |
| `g 2` | Investigation Blueprints & Guided Onboarding Studio |
| `g 3` | Audit Chain Explorer Studio |
| `g 4` | Entity Comparison & Side-by-Side Diff Matrix Studio |
| `g 5` | Temporal Replay & Graph Evolution Studio |
| `g 6` | Ontology Health, Quality & Coverage Diagnostics Studio |
| `g 7` | Bulk Triage & Multi-Entity Batch Operations Studio |
| `g 8` | Relationship & Link Intelligence Matrix Studio |
| `g 9` | Evidence Vault & Forensic Artifact Explorer Studio |
| `g 0` | Property Assertions & Conflict Resolution Studio |
| `g -` | Case Executive Readiness & Release Gate Studio |
| `g =` | Cross-Case Investigation Diff & Overlap Comparison Studio |
| `g ]` | Ego-Network & N-Hop Subgraph Extraction Studio |
| `g ;` | Temporal Anomaly & Activity Burst Detector Studio |
| `g '` | Entity Alias, Identifier & Handle Correlation Studio |
| `g .` | Adversarial Red-Team Coverage & Blind-Spot Analysis Studio |
| `g x` | STIX 2.1 Indicator Studio |
| `g f` | Cases & Archives Studio |
| `g w` | Saved Views & Workspaces Studio |
| `\` | Toggle split-pane workbench |
| `g \` | Toggle split / open the recommended layout preset |
| `?` | Toggle keyboard shortcuts reference |
| `Esc` | Close shortcuts modal, or clear pending `g` chord |
| `⌘K` / `Ctrl+K` | Command palette (search all 44 studios by label, domain, view id, or `g` chord; `Enter` opens primary, `Shift+Enter` opens Split View) |

## Troubleshooting

| What you see | What to do |
| --- | --- |
| `bastion: command not found` | `cargo install --path .` puts the binary in `~/.cargo/bin`. Add that directory to `PATH`, or run `~/.cargo/bin/bastion`. |
| The welcome screen says Claude Code or Codex is missing | Collection still works. Install the CLI, or set `[agent] active` to a program that is on `PATH`. Confirm with `bastion doctor`. |
| `doctor` exits with an error | A check landed in `warn`, usually the database integrity check. The path is in the doctor output. Missing optional programs are reported as `missing` and do not by themselves fail doctor. |
| You cannot find the database or logs | `bastion config` prints every resolved path. |
| A collector fails for one target and the others succeed | Open Jobs, or re-run with `--collector`. The log file has the underlying error. Pass `--debug` and try again. |
| HTTP collection stops on a redirect to a private address | That refusal is intentional. Set `network.allow_private_redirects = true` only when you mean to follow that redirect. |
| `unknown collector` | Use `dns`, `rdap`, `http`, `tls`, `ct`, `ip`, `repository`, `file`, `email`, `username`, `subdomain`, or a configured external id. |
| Repository collection is unavailable | Install `git`. `gh` is optional and only adds GitHub metadata. |
| The agent runs but proposes nothing | You can still use the answer as reading. Proposals appear only when the reply contains an `os-int-actions` block. Accepting is a separate step. |
| A custom tool never runs | Palette **Show Tools**. Passive tools are listed as passive. Active tools show `⊘` (ASCII `no`) and `refused:` with the reason. There is no enable toggle. Typical causes: the program is not on `PATH`, `accepts` lists no known target kind, the argument template is invalid, or `activity` is `active`. |
| The interface looks cramped | Widen the terminal. The Inspector is a side pane at 110 columns or more, and a bottom drawer below that. The minimum size is 80×24. |

Logs are daily files under the data directory. Redact anything sensitive before you attach a log to a bug report. The [bug report template](../.github/ISSUE_TEMPLATE/bug_report.md) asks for `bastion doctor` output.

## Using it responsibly

Bastion stores data on the machine that runs it. Built-in collectors fetch public records you ask for. Subprocesses are started with an explicit argument list, a timeout, a bounded output buffer, and a process-group kill on cancel. They are not started through a shell.

Do not use Bastion to access systems you are not authorized to investigate, to harass people, or to collect personal data without a lawful basis. You are responsible for the law, the terms of service, and the organizational rules that apply to your work.

To report a vulnerability in Bastion itself, follow [SECURITY.md](../SECURITY.md). Please use a private report rather than a public issue.

## See also

- [README](../README.md) — install and a first session
- [Examples](examples.md) — copy-paste investigations, tools, agents, and export
- [FAQ](faq.md) — pages versus entities, badges, paths, and the cases that look like failures
- [Ontology](ontology.md) — object types, link verbs, Actions, Object View
- [Database tables](schema.md) — what each SQLite table stores
- [Connectors](connectors.md) — Evidence Batch sidecars, STIX/MISP/CSV ingest, API keys
- [Playbooks](playbooks.md) — YAML schema, bundled files, watch sets, caps
- [Ontology Exchange Format](ontology-exchange.md) — export JSON, EvidenceBatch, and version bumps
- [Collaboration](collaboration.md) — markings, audit, roles, shared data dir, threat model
- [ARCHITECTURE.md](ARCHITECTURE.md) — module map and design decisions
- [CONTRIBUTING.md](../CONTRIBUTING.md) — development setup and pull requests
- [SECURITY.md](../SECURITY.md) — vulnerability reports
