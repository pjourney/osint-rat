# Bastion

**Bastion — Local-First OSINT Ontology Workbench.** A single-binary Rust investigation platform with an embedded React/TypeScript Gotham-grade web workbench (`bastion ui`), a terminal workbench (`bastion`), and a scriptable CLI (`bastion`; `os-int` remains the compatibility alias).

Fuse public records into objects and links, keep provenance on every assertion, and keep humans in control of every write—including AI proposals. Collectors are plugins. The graph and the resolution engine are the product.

Formerly `os-int` / `osint-rat`. The library crate stays `os_int`. The SQLite file stays `os-int.sqlite3`. Archives stay `os-int-investigation` Format 5.

## Core pillars

### Ontology and provenance

- SQLite schema **V17** (immutable `entity_merges` ledger for transactional unmerge).
- Provenance on every record: `collected`, `external`, `analyst`, `analytical`, `agent`, rendered as **`COL` / `EXT` / `ANL` / `AI`**. Analytical derivations and AI inference are never relabelled as collected fact.
- NATO Admiralty reliability/credibility grades **`A1`–`F6`** on sources, findings, and assertions.
- Bi-temporal modelling: valid time (`as_of`) and transaction time (`known_at`).
- Per-property assertions and conflict triage. Recommended winners are advisory; apply requires a dry-run, then an audited write.
- Append-only audit log with a per-investigation **SHA-256** hash chain.
- **Ed25519** release signing and offline custody verification (`bastion release`).
- TLP marking-ceiling enforcement from **`TLP:CLEAR`** through **`TLP:RED`** (plus `unmarked` and `TLP:AMBER+STRICT`). Queries, studios, and exports honour `--max-marking` / `?max_marking=`.

### 44-studio embedded web workbench (`bastion ui`)

`bastion ui` serves the SPA and the localhost ontology API on loopback (`127.0.0.1:8787` by default). The left rail groups all **44** studios into six collapsible domains (`web/src/components/leftRailGroups.ts`):

| Domain | Studios |
| --- | --- |
| **Command** | Workspace, Mission Control, Portfolio, Cases & Archives, Saved Views |
| **Ontology & Identity** | Ontology, Triad, Dossier 360, Dossier, Compare, Identifiers, Resolution, Bulk Triage, Assertions |
| **Graph & Spatial** | Graph, Geo Map, Pathfinder, Ego Net, Relationships, Intel |
| **Temporal & Detection** | Timeline, Replay, Anomalies, Snapshot Δ |
| **Analysis & Reporting** | ACH Studio, ACH Sim, OQL Studio, Query Builder, Briefing, Notebook, Lineage |
| **Governance & Collection** | Release Gate, Blind Spots, Health, Evidence Vault, Audit, Audit Chain, Governance, Case Diff, Blueprints, Playbooks, Collectors, AI Review, STIX Studio |

**Split View** opens a second studio beside the primary pane (`\` toggles; `g \` opens the recommended layout). **`⌘K` / `Ctrl+K`** opens the command palette over every studio, `g` chord, case, and cross-case entity hit. **Enter** opens the highlighted studio in the primary pane; **Shift+Enter** opens it in Split View. Navigation uses **`g`** chords (`g o` Workspace, `g g` Graph, `g z` Dossier 360, and the rest of the rail).

### Analytical engines

- ACH matrix plus the ACH Sensitivity Simulator (leave-one-out diagnosticity, stress tests, read-only what-if).
- Typed OQL and the Visual Query Builder (compiled OQL, TLP-safe facets).
- Graph: k-shortest simple paths, min-cut / mandatory chokepoints, ego-network / N-hop extraction, and missing-edge link prediction (analytical `ANL` leads only; never auto-links).
- Temporal Replay of bi-temporal keyframes, and z-score activity-burst / dormancy / co-occurrence anomaly detection.
- Identifier, alias, and handle correlation (advisory collisions; never auto-merges).
- Adversarial red-team blind-spot coverage (read-only; never runs collectors).
- Cross-case entity pivot and two-case diff after marking-ceiling redaction.
- Exchange: STIX 2.1, GraphML, CSV, Markdown, HTML dossier, and Format 5 `os-int-investigation` archives.

### Hard safety boundaries

- Built-in collectors are **passive**. Active tools and sidecars marked `active` are refused. Subprocesses take an explicit argv and never go through a shell.
- **Zero silent AI writeback.** Agent output lands in the HITL review queue. Accept requires an explicit confirm (`Shift+A` then `y` in the TUI; `--yes` on the CLI).
- **Zero automatic identity merges.** Candidate pairs stay suggestions. Confirmed merges write the reversible V17 ledger.
- Untrusted collected material is fenced (`<<<UNTRUSTED …>>>`) before an agent sees it. Claude Code is invoked with `--tools ""`.

## Quickstart

Rust **1.89+**, edition 2024. SQLite is bundled.

```bash
git clone https://github.com/pjourney/bastion.git
cd bastion
cargo install --path .
```

Linux and macOS, from a **published** tagged GitHub Release (checksum-verified into `~/.local/bin`). Pin both the script URL and `OS_INT_VERSION` to the same tag, not `main`:

```bash
OS_INT_VERSION=v0.2.1 curl -fsSL https://raw.githubusercontent.com/pjourney/bastion/v0.2.1/scripts/install.sh | bash
```

Until the crate is on crates.io:

```bash
cargo binstall --git https://github.com/pjourney/bastion
```

Windows: download the `os-int-x86_64-pc-windows-msvc.zip` asset from [Releases](https://github.com/pjourney/bastion/releases) and verify the `.sha256` file. Details: [docs/install.md](docs/install.md).

```bash
bastion --version
bastion doctor
bastion ui --case "Example Corp"     # embedded web workbench (loopback)
bastion                              # terminal workbench
bastion open "Example Corp"
```

`doctor` reports the database, config file, and whether common programs (`claude`, `codex`, `dig`, `whois`, `git`, `gh`, `exiftool`, `curl`, `openssl`, `subfinder`, `amass`) are on `PATH`. Missing programs are optional. A database warning makes `doctor` exit non-zero.

### Demo case

[`examples/demo-case/`](examples/demo-case/) is a documentation-range fixture (`example.com`, `192.0.2.0/24`, including `192.0.2.1`). It already has a cited graph, a resolved hostname, playbook output, and findings that cite sources. No network is required.

```bash
mkdir -p /tmp/os-int-demo
alias bastion-demo='bastion --data-dir /tmp/os-int-demo --config /tmp/os-int-demo/config.toml'
bastion-demo import examples/demo-case
bastion-demo ui --case "Example Corp"
# or: bastion-demo open "Example Corp"
```

### Paths and environment

Override locations with `--config`, `--data-dir`, then **`BASTION_*`**, then **`OS_INT_*`**:

| Setting | Precedence |
| --- | --- |
| Config file | `--config` → `BASTION_CONFIG` → `OS_INT_CONFIG` → platform config dir |
| Data directory | `--data-dir` → `BASTION_DATA_DIR` → `OS_INT_DATA_DIR` → `storage.data_dir` → platform default |
| API token | `--token` → `[api].token` → `BASTION_API_TOKEN` → `OS_INT_API_TOKEN` → ephemeral |

If a `bastion` platform directory already exists, that directory is preferred. Otherwise the default stays under `os-int` so existing cases are not orphaned. The database file remains `os-int.sqlite3`.

| Platform | Config | Data |
| --- | --- | --- |
| Linux | `~/.config/os-int/config.toml` | `~/.local/share/os-int/` |
| macOS | `~/Library/Application Support/os-int/config.toml` | `~/Library/Application Support/os-int/` |
| Windows | `%APPDATA%\os-int\config.toml` | `%APPDATA%\os-int\` |

## Command line

Global flags: `--config`, `--data-dir`, `--debug`, `--plain`, `--json`, `--yes`. `bastion help <command>` prints one command.

```text
bastion                                      # terminal workbench
bastion ui [--case NAME]                     # embedded web workbench
bastion new "Example Corp" -d "Public site"
bastion collect domain example.com --investigation "Example Corp"
bastion ingest ./bundle.json --format stix --investigation "Example Corp"
bastion playbook run domain-infra --investigation "Example Corp" --target example.com
bastion oql 'kind = domain AND degree >= 1' --case "Example Corp"
bastion search-around "Example Corp" E-1 --hops 2
bastion graph path "Example Corp" E-1 E-2
bastion pivot lookup example.com
bastion report "Example Corp" --format markdown -o ./example.md
bastion export "Example Corp" --format stix -o ./bundle.json
bastion marking set "Example Corp" TLP:AMBER
bastion audit verify "Example Corp"
bastion release verify ./export --attestation ./export/release-attestation.json --public-key ./operator.pub
bastion serve --token "$BASTION_API_TOKEN"
bastion doctor
```

Collector ids: `dns`, `rdap`, `http`, `tls`, `ct`, `ip`, `repository`, `file`, `email`, `username`, `subdomain`. Built-in playbooks: `domain-infra`, `mail-policy`, `cert-estate`, `repo-surface`.

## Architecture and docs

| Document | What it covers |
| --- | --- |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | Layers, data flow, storage, and recorded decisions |
| [docs/guide.md](docs/guide.md) | Day-to-day workbench, collectors, CLI, and configuration |
| [docs/ontology-exchange.md](docs/ontology-exchange.md) | Format 5 archive, Evidence Batch, STIX / GraphML / CSV / HTML |
| [CONTRIBUTING.md](CONTRIBUTING.md) | Development setup and pull-request bar |
| [SECURITY.md](SECURITY.md) | Vulnerability reporting |

Also: [docs/install.md](docs/install.md) · [docs/api.md](docs/api.md) · [docs/ontology.md](docs/ontology.md) · [docs/schema.md](docs/schema.md) · [docs/plugins.md](docs/plugins.md) · [VISION.md](VISION.md)

## Develop

```bash
cd web && npm ci && npm run build && cd ..
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
```

```bash
cargo run -- --data-dir /tmp/os-int-dev --config /tmp/os-int-dev/config.toml
```

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.
