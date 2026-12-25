//! Command-line interface. `bastion` with no subcommand launches the TUI.

use std::path::PathBuf;
use std::sync::Arc;

use crate::app::App;
use crate::collectors::{CollectorContext, CollectorRegistry, CollectorSettings, NetContext};
use crate::config::Config;
use crate::files::InvestigationFiles;
use crate::ingest::{
    IngestFormat, IngestOptions, ObservableMapping, guess_format, ingest, read_ingest_file,
};
use crate::jobs::JobContext;
use crate::model::{
    AdmiraltyRating, AgentAction, AlertStatus, AuditKind, Confidence, DEFAULT_MAX_CYCLE_LEN,
    DEFAULT_SEARCH_HOPS, EntityKind, EvidenceKind, EvidenceStance, EvidenceWeight,
    HypothesisStatus, JobRecord, JobStatus, MAX_CONCURRENT_PLAYBOOK_JOBS, Marking,
    NewPropertyAssertion, PageKind, Provenance, RefKind, Role, Target, TargetKind, TemporalQuery,
    Timestamp, WatchCondition, WatchSeverity, Workspace, ach_matrix, analyze_corroboration_as_of,
    diff_graph_as_of, now, redact_investigation, snapshot_as_of,
};
use crate::paths::AppPaths;
use crate::playbook::{
    ExecuteOptions, bind_resolve_plan, bundled_ids, execute, load_playbook, plan_playbook,
};
use crate::storage::{ApplyContext, NewPage, Store};
use crate::tools::ToolRegistry;
use chrono::{DateTime, SubsecRound, Utc};
use clap::{ArgGroup, Parser, Subcommand};
use color_eyre::eyre::{Result, WrapErr};
use tokio_util::sync::CancellationToken;
use tracing_appender::non_blocking::WorkerGuard;
use uuid::Uuid;

#[derive(Debug, Parser)]
#[command(
    name = "bastion",
    version,
    about = "Bastion — Ontology Workbench",
    long_about = "\
Bastion keeps an investigation in the terminal: pages, public records, notes, and a local agent CLI.

With no subcommand it opens the workbench on the last investigation, or the welcome screen when you have none. `bastion help <command>` prints one command. The user guide is docs/guide.md. The `os-int` binary remains a compatibility alias."
)]
pub struct Cli {
    /// Path to config.toml. Overrides BASTION_CONFIG, then OS_INT_CONFIG, then the platform config directory.
    #[arg(long, global = true)]
    pub config: Option<PathBuf>,
    /// Data directory. Overrides BASTION_DATA_DIR, then OS_INT_DATA_DIR, then storage.data_dir, then the platform default.
    #[arg(long, global = true)]
    pub data_dir: Option<PathBuf>,
    /// Write debug logs to the daily log file. Does not print logs into the workbench.
    #[arg(long, global = true)]
    pub debug: bool,
    /// ASCII glyphs, no colour, and motion off. Use with a screen reader or a dumb terminal.
    ///
    /// `BASTION_PLAIN` and `OS_INT_PLAIN` are presence-based like `NO_COLOR`: `1`, empty, `yes`, and `on` enable them.
    /// `false`, `0`, `no`, `off`, and `n` disable them.
    #[arg(long, global = true)]
    pub plain: bool,
    /// Machine-readable JSON for list commands.
    #[arg(long, global = true)]
    pub json: bool,
    /// Confirm a write without an interactive prompt. Required when stdin is not a TTY.
    #[arg(long, global = true)]
    pub yes: bool,
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Open an investigation in the workbench.
    ///
    /// Matches the name, the UUID, or a unique UUID prefix. Stays in the terminal UI until you quit.
    Open {
        /// Investigation name, UUID, or unique UUID prefix.
        name: String,
    },
    /// Create an investigation and open it in the workbench.
    ///
    /// Stays in the terminal UI until you quit. To create a case and return to the shell, use
    /// `collect --investigation`.
    New {
        /// Name of the case. Must be unique.
        name: String,
        /// Description. Markdown reports use this as the executive summary.
        #[arg(short, long)]
        description: Option<String>,
    },
    /// List investigations.
    ///
    /// Prints the name, an id prefix, and counts of pages, sources, findings, and entities.
    /// The most recently updated case is first.
    List,
    /// Export an investigation as a portable directory or interoperability format.
    ///
    /// Writes `investigation.osint.json` plus a `files/` tree of snapshots, reports, and other
    /// artifacts. Paths inside the manifest are relative. Also supports STIX 2.1, GraphML, CSV
    /// graph views, and a self-contained offline HTML dossier.
    Export {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Directory (archive / csv) or file (geojson / stix / graphml / html / csv-*) to create.
        /// Use `-` to write a single-file format to stdout.
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// `archive` (default), `geojson`, `stix`, `graphml`, `csv` / `csv-nodes` / `csv-edges`, or `html`.
        #[arg(long, default_value = "archive")]
        format: String,
        /// Strip records above this TLP ceiling (`tlp-green`, `TLP:AMBER`, …).
        #[arg(long)]
        max_marking: Option<String>,
        /// Bi-temporal valid-time as-of (RFC3339). Filters relationships and assertions.
        #[arg(long)]
        as_of: Option<String>,
        /// Optional transaction-time ceiling (requires `--as-of`).
        #[arg(long)]
        known_at: Option<String>,
    },
    /// Write GeoJSON for entities that have a country, prefix, or coordinates.
    Geojson {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// File to write. Defaults to `<sanitized-name>.geojson`.
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Print entity pairs that share an Event, a source, or a time window.
    Cooccur {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Window in hours for instants (default 24).
        #[arg(long)]
        window: Option<u64>,
    },
    /// Import a previously exported investigation.
    ///
    /// Refuses an archive whose investigation id is already in this data directory unless
    /// `--rename` is set. A colliding name is adjusted so it stays unique.
    Import {
        /// Export directory, or the `investigation.osint.json` file inside it.
        path: PathBuf,
        /// Assign a new id when an investigation with the same id already exists.
        #[arg(long)]
        rename: bool,
    },
    /// Run passive collectors and store the results.
    ///
    /// The first argument is a target kind (`domain`, `ip`, `url`, `email`, `asn`, `repository`,
    /// `file`, `username`) or a value Bastion can guess (`example.com`). `--collector dns` runs
    /// one collector. Without it, the default set for that kind runs: a domain runs dns, rdap,
    /// http, tls, ct, and subdomain; an email runs dns, ct, and email; a username runs username;
    /// an IP runs rdap and ip.
    ///
    /// `--investigation` selects the case. A new name is created. A UUID that does not exist is
    /// an error. With no investigation flag, the most recently updated case is used, or one is
    /// created and named after the target.
    Collect {
        /// Target kind, or a value to guess from when `target` is omitted.
        kind: String,
        /// Target value. Omit when `kind` is itself a value such as `example.com`.
        target: Option<String>,
        /// Case to write into. Created when the name is new.
        #[arg(short, long)]
        investigation: Option<String>,
        /// One collector id (`dns`, `rdap`, `http`, `tls`, `ct`, `ip`, `repository`, `file`, `email`, `username`, `subdomain`, or a configured external id).
        #[arg(short, long)]
        collector: Option<String>,
    },
    /// Import STIX, MISP, CSV/JSON observables, or an Evidence Batch into a case.
    ///
    /// The file is parsed, then applied through the same transaction as a collector. Re-ingest
    /// of identical content is idempotent (duplicate sources are marked seen).
    Ingest {
        /// Path to the STIX, MISP, CSV, JSON, or Evidence Batch file.
        path: PathBuf,
        /// `stix`, `misp`, `csv`, `json`, or `batch`. Guessed from the file name when omitted.
        #[arg(short, long)]
        format: Option<String>,
        /// Case to write into. Created when the name is new.
        #[arg(short, long)]
        investigation: Option<String>,
        /// Default entity kind for a single-column CSV (`domain`, `ip`, …).
        #[arg(long)]
        kind: Option<String>,
        /// Column mapping, e.g. `kind=type,value=indicator`.
        #[arg(long)]
        map: Option<String>,
    },
    /// Write a Markdown or JSON report.
    ///
    /// `json` writes JSON. Any other format value writes Markdown. Without `--output`, the file
    /// is saved under the investigation's `reports/` directory and the path is printed.
    Report {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// `markdown` (default) or `json`.
        #[arg(short, long, default_value = "markdown")]
        format: String,
        /// Copy the report to this path as well as storing it in the investigation.
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Strip records above this TLP ceiling before rendering (`tlp-green`, `TLP:AMBER`, …).
        #[arg(long)]
        max_marking: Option<String>,
    },
    /// Run, list, or validate a playbook.
    ///
    /// Bundled ids: `domain-infra`, `mail-policy`, `cert-estate`, `repo-surface`.
    /// A YAML file is also accepted. Finding templates and merges stay pending until accept.
    /// Active tools are refused.
    Playbook {
        #[command(subcommand)]
        command: PlaybookCommand,
    },
    /// Declarative passive watch rules, evaluation, and playbook watch-sets.
    ///
    /// `watch add|list|remove|evaluate` manage local analytical rules. `watch playbook`
    /// re-runs a playbook's collect steps. Evaluation never probes, never merges, and
    /// never silently mutates collected facts.
    Watch {
        #[command(subcommand)]
        command: WatchCommand,
    },
    /// List or triage analytical alerts produced by watch evaluation.
    Alerts {
        #[command(subcommand)]
        command: AlertsCommand,
    },
    /// Check the local environment.
    ///
    /// Reports the database, config file, log directory, proxy or direct network, and whether
    /// `claude`, `codex`, `dig`, `whois`, `git`, `gh`, `exiftool`, `curl`, `openssl`,
    /// `subfinder`, and `amass` are on PATH. A missing program is optional. A warning, usually
    /// from the database integrity check, makes this command exit non-zero.
    Doctor,
    /// Print the resolved configuration path and data directory.
    ///
    /// Also prints the database path and the log directory after flags, environment variables,
    /// and `storage.data_dir` have been applied.
    Config,
    /// Show or set the Traffic Light Protocol marking on a case (or an object).
    Marking {
        #[command(subcommand)]
        command: MarkingCommand,
    },
    /// List, add, or change case members (`owner` / `analyst` / `reader`).
    Team {
        #[command(subcommand)]
        command: TeamCommand,
    },
    /// List or verify the append-only audit log.
    Audit {
        #[command(subcommand)]
        command: AuditCommand,
    },
    /// Ed25519 release signing and offline chain-of-custody verification.
    Release {
        #[command(subcommand)]
        command: ReleaseCommand,
    },
    /// Competing hypotheses and the ACH evidence matrix.
    Hypothesis {
        #[command(subcommand)]
        command: HypothesisCommand,
    },
    /// Grade sources with NATO Admiralty ratings (`A1`‥`F6`).
    Source {
        #[command(subcommand)]
        command: SourceCommand,
    },
    /// Grade findings with NATO Admiralty ratings (`A1`‥`F6`).
    Finding {
        #[command(subcommand)]
        command: FindingCommand,
    },
    /// Grade property assertions with NATO Admiralty ratings (`A1`‥`F6`).
    Assertion {
        #[command(subcommand)]
        command: AssertionCommand,
    },
    /// Corroboration and circular-reporting analysis for a case.
    Corroboration {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Strip records above this TLP ceiling before analysis.
        #[arg(long)]
        max_marking: Option<String>,
        /// Valid-time as-of (RFC3339).
        #[arg(long)]
        as_of: Option<String>,
        /// Transaction-time ceiling (RFC3339); requires `--as-of`.
        #[arg(long)]
        known_at: Option<String>,
    },
    /// Run a typed Ontology Query Language (OQL) expression over visible entities.
    Oql {
        /// OQL expression (`kind = domain AND degree >= 1`).
        query: String,
        /// Investigation name, UUID, or unique UUID prefix.
        #[arg(long = "case")]
        case: Option<String>,
        /// Valid-time as-of (RFC3339).
        #[arg(long)]
        as_of: Option<String>,
        /// Transaction-time ceiling (RFC3339); requires `--as-of`.
        #[arg(long)]
        known_at: Option<String>,
        /// Strip records above this TLP ceiling before evaluation.
        #[arg(long)]
        max_marking: Option<String>,
    },
    /// Save, list, run, or delete named OQL views.
    View {
        #[command(subcommand)]
        command: ViewCommand,
    },
    /// Show, set, clear, or validate a per-case ontology schema.
    Schema {
        #[command(subcommand)]
        command: SchemaCommand,
    },
    /// Cross-case entity pivot: lookup a value or find overlaps across investigations.
    Pivot {
        #[command(subcommand)]
        command: PivotCommand,
    },
    /// Diff two passive collector snapshots (time-window or source/run).
    ///
    /// Time-window: `--from` / `--to` (RFC3339), optional `--collector`.
    /// Source/run: `--base-source` / `--head-source` (`S-n` or UUID), or
    /// `--collector dns --latest` for the two most recent runs of that collector.
    /// Optional `--max-marking` redacts before diffing. `--json` / `--markdown` select output.
    Diff {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Start valid-time (RFC3339) for a time-window diff.
        #[arg(long)]
        from: Option<String>,
        /// End valid-time (RFC3339) for a time-window diff.
        #[arg(long)]
        to: Option<String>,
        /// Base collector run (`S-n` or UUID).
        #[arg(long)]
        base_source: Option<String>,
        /// Head collector run (`S-n` or UUID).
        #[arg(long)]
        head_source: Option<String>,
        /// Optional collector id scope (`dns`, `rdap`, …). Required with `--latest`.
        #[arg(long)]
        collector: Option<String>,
        /// Diff the two most recent runs of `--collector`.
        #[arg(long)]
        latest: bool,
        /// Strip records above this TLP ceiling before diffing (`tlp-green`, `TLP:AMBER`, …).
        #[arg(long)]
        max_marking: Option<String>,
        /// Print a Markdown report instead of the compact text summary.
        #[arg(long)]
        markdown: bool,
    },
    /// Print Object View JSON for an entity (`E-n`) or page (`P-n`).
    Get {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Short reference (`E-1`) or UUID.
        reference: String,
    },
    /// List visible entities as JSON (scriptable).
    Objects {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Optional entity kind filter (`domain`, `ip`, …).
        #[arg(long)]
        kind: Option<String>,
    },
    /// Inspect entity property assertions (per-property provenance and history).
    Entity {
        #[command(subcommand)]
        command: EntityCommand,
    },
    /// Search Around a seed entity and print JSON.
    #[command(name = "search-around")]
    SearchAround {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Seed entity short reference (`E-1`), UUID, or exact value (`example.com`).
        seed: String,
        /// Hop depth (default 2).
        #[arg(long)]
        hops: Option<u32>,
        /// Optional entity kind filter.
        #[arg(long)]
        kind: Option<String>,
        /// Optional link-type filter (`resolves_to`, …).
        #[arg(long)]
        link: Option<String>,
        /// Valid-time as-of (RFC3339). Filters edges by `valid_from`/`valid_to`.
        #[arg(long)]
        as_of: Option<String>,
        /// Transaction-time ceiling (RFC3339). Keeps rows with `created_at`/`asserted_at` ≤ this.
        #[arg(long)]
        known_at: Option<String>,
    },
    /// Graph intelligence: paths, centrality, communities, pattern-of-life, co-occurrence.
    Graph {
        #[command(subcommand)]
        command: GraphCommand,
    },
    /// Full-text search across entities, sources, findings, notes, and events.
    Search {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Free-text query (domains, emails, IPs, words). FTS operators are treated as text.
        query: String,
        /// Optional row kind filter (`entity`, `source`, `finding`, `note`, `event`).
        #[arg(long)]
        kind: Option<String>,
        /// Maximum hits to return (default 50, max 200).
        #[arg(long)]
        limit: Option<u32>,
        /// Opaque cursor from a previous page's `next_cursor`.
        #[arg(long)]
        cursor: Option<String>,
    },
    /// Suggest, propose, or apply entity resolution. Merge is an analyst action; propose stays pending.
    Resolve {
        #[command(subcommand)]
        command: ResolveCommand,
    },
    /// Serve the localhost ontology HTTP API (read + Action propose).
    Serve {
        /// Bind address. Defaults to `[api].bind` then `127.0.0.1:8743`.
        #[arg(long)]
        bind: Option<String>,
        /// Bearer token. Defaults to `[api].token`, then `BASTION_API_TOKEN`, then `OS_INT_API_TOKEN`, then an ephemeral token.
        #[arg(long)]
        token: Option<String>,
        /// Allow binding to a non-loopback address. Refused by default.
        #[arg(long)]
        allow_non_loopback: bool,
    },
    /// Launch the embedded Gotham-grade web UI (API + SPA on loopback).
    Ui {
        /// Bind address. Defaults to `127.0.0.1:8787`.
        #[arg(long, default_value = "127.0.0.1:8787")]
        bind: String,
        /// Investigation name, UUID, or unique UUID prefix to select on launch.
        #[arg(long)]
        case: Option<String>,
        /// Bearer token. Defaults to `[api].token`, then `BASTION_API_TOKEN`, then `OS_INT_API_TOKEN`, then an ephemeral token.
        #[arg(long)]
        token: Option<String>,
        /// Do not open a system browser.
        #[arg(long)]
        no_open: bool,
        /// Allow binding to a non-loopback address. Refused by default.
        #[arg(long)]
        allow_non_loopback: bool,
    },
    /// Measure load/query times for synthetic graphs (1k / 10k / 100k).
    Bench {
        /// Comma-separated entity counts. Default: `1000,10000,100000`.
        #[arg(long)]
        sizes: Option<String>,
    },
    /// Preview cockpit themes without opening the workbench.
    Theme {
        #[command(subcommand)]
        command: ThemeCommand,
    },
    /// Print the Case home dashboard (targets, glance, NEXT).
    Case {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
    },
    /// List or decide Review items (`X-n` refs). Accept always requires `--yes` or an interactive y.
    Review {
        #[command(subcommand)]
        command: ReviewCommand,
    },
    /// List jobs for a case.
    Jobs {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
    },
    /// List findings and sources (Evidence board).
    Evidence {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
    },
    /// List tools. Active tools are refused, with no enable option.
    Tools,
}

#[derive(Debug, Subcommand)]
pub enum EntityCommand {
    /// List property assertions for an entity (`E-n` or UUID).
    Assertions {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Entity short reference (`E-1`) or UUID.
        entity: String,
        /// Include superseded history.
        #[arg(long)]
        history: bool,
    },
    /// Assert (or supersede) a property value, optionally with a valid-time window.
    Assert {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Entity short reference (`E-1`) or UUID.
        entity: String,
        /// Property key.
        key: String,
        /// Property value.
        value: String,
        /// Inclusive valid-from (RFC3339).
        #[arg(long)]
        valid_from: Option<String>,
        /// Inclusive valid-to (RFC3339).
        #[arg(long)]
        valid_to: Option<String>,
        /// Optional NATO Admiralty grade (`A1`‥`F6`).
        #[arg(long)]
        admiralty: Option<String>,
    },
    /// Inspect unresolved post-merge property conflicts on an entity.
    Conflicts {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Entity short reference (`E-1`) or UUID.
        entity: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum GraphCommand {
    /// Shortest simple paths between two entities.
    Path {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// From entity (`E-n`, UUID, or exact value).
        from: String,
        /// To entity (`E-n`, UUID, or exact value).
        to: String,
        /// Follow relationship direction only.
        #[arg(long)]
        directed: bool,
        /// Maximum hops (default 8).
        #[arg(long)]
        max_hops: Option<usize>,
        /// Maximum equal-length paths to return (default 3, max 10).
        #[arg(long)]
        max_paths: Option<usize>,
        /// Valid-time as-of (RFC3339).
        #[arg(long)]
        as_of: Option<String>,
        /// Transaction-time ceiling (RFC3339).
        #[arg(long)]
        known_at: Option<String>,
    },
    /// Shared undirected neighbors and similarity scores.
    Common {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Left entity (`E-n`, UUID, or exact value).
        left: String,
        /// Right entity (`E-n`, UUID, or exact value).
        right: String,
        /// Valid-time as-of (RFC3339).
        #[arg(long)]
        as_of: Option<String>,
        /// Transaction-time ceiling (RFC3339).
        #[arg(long)]
        known_at: Option<String>,
    },
    /// Deterministic missing-edge link prediction (analytical lead only; never auto-links).
    Predict {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Restrict to pairs involving one entity (`E-n`, UUID, value, or label).
        #[arg(long)]
        entity: Option<String>,
        /// Minimum shared neighbors (default 1).
        #[arg(long = "min-common")]
        min_common: Option<usize>,
        /// Maximum predicted links to list (default 20, clamp 1..=200).
        #[arg(long)]
        limit: Option<usize>,
        /// Valid-time as-of (RFC3339).
        #[arg(long)]
        as_of: Option<String>,
        /// Transaction-time ceiling (RFC3339).
        #[arg(long)]
        known_at: Option<String>,
    },
    /// Weakly connected components.
    Components {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Omit components smaller than this size from the listing.
        #[arg(long)]
        min_size: Option<usize>,
        /// Valid-time as-of (RFC3339).
        #[arg(long)]
        as_of: Option<String>,
        /// Transaction-time ceiling (RFC3339).
        #[arg(long)]
        known_at: Option<String>,
    },
    /// Bridges and articulation points (chokepoints).
    Bridges {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Valid-time as-of (RFC3339).
        #[arg(long)]
        as_of: Option<String>,
        /// Transaction-time ceiling (RFC3339).
        #[arg(long)]
        known_at: Option<String>,
    },
    /// PageRank, betweenness, and k-core centrality.
    Centrality {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Limit to the top N entities (after PageRank sort).
        #[arg(long)]
        top: Option<usize>,
        /// Treat relationships as directed (default: undirected co-linkage).
        #[arg(long)]
        directed: bool,
        /// Valid-time as-of (RFC3339).
        #[arg(long)]
        as_of: Option<String>,
        /// Transaction-time ceiling (RFC3339).
        #[arg(long)]
        known_at: Option<String>,
        /// Marking ceiling (`tlp-clear` … `tlp-red`); redacts before analysis.
        #[arg(long)]
        max_marking: Option<String>,
    },
    /// Deterministic Label Propagation communities with modularity.
    Communities {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Omit communities smaller than this size from the listing.
        #[arg(long)]
        min_size: Option<usize>,
        /// Valid-time as-of (RFC3339).
        #[arg(long)]
        as_of: Option<String>,
        /// Transaction-time ceiling (RFC3339).
        #[arg(long)]
        known_at: Option<String>,
        /// Marking ceiling (`tlp-clear` … `tlp-red`); redacts before analysis.
        #[arg(long)]
        max_marking: Option<String>,
    },
    /// Cadence, quiet gaps, and burst / anomaly pattern-of-life report.
    #[command(name = "pattern-of-life")]
    PatternOfLife {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Restrict to one entity (`E-n`, UUID, value, or label).
        #[arg(long)]
        entity: Option<String>,
        /// Local timezone offset in minutes from UTC (`-720`..=`840`; default 0).
        #[arg(long)]
        tz_offset: Option<i32>,
        /// Burst bucket width in seconds (default 86400; reject 0 or values above ~100y).
        #[arg(long)]
        bucket_secs: Option<u64>,
        /// Burst z-score threshold (default 2.0; must be finite and > 0).
        #[arg(long)]
        z_threshold: Option<f64>,
        /// Valid-time as-of (RFC3339).
        #[arg(long)]
        as_of: Option<String>,
        /// Transaction-time ceiling (RFC3339).
        #[arg(long)]
        known_at: Option<String>,
        /// Marking ceiling (`tlp-clear` … `tlp-red`); redacts before analysis.
        #[arg(long)]
        max_marking: Option<String>,
    },
    /// Temporal co-occurrence pairs (analytical lead only; never auto-links).
    #[command(name = "co-occurrence")]
    CoOccurrence {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Co-occurrence window in seconds (default 3600; reject 0 or values above ~100y).
        #[arg(long)]
        window_secs: Option<u64>,
        /// Minimum co-occurrence count to include a pair (default 2).
        #[arg(long)]
        min_count: Option<usize>,
        /// Maximum pairs to list (default 25).
        #[arg(long)]
        limit: Option<usize>,
        /// Valid-time as-of (RFC3339).
        #[arg(long)]
        as_of: Option<String>,
        /// Transaction-time ceiling (RFC3339).
        #[arg(long)]
        known_at: Option<String>,
        /// Marking ceiling (`tlp-clear` … `tlp-red`); redacts before analysis.
        #[arg(long)]
        max_marking: Option<String>,
    },
    /// Diff two valid-time snapshots of the graph/property bag.
    Diff {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Start valid-time (RFC3339).
        #[arg(long)]
        from: String,
        /// End valid-time (RFC3339).
        #[arg(long)]
        to: String,
        /// Optional shared transaction-time ceiling (RFC3339).
        #[arg(long)]
        known_at: Option<String>,
    },
    /// Structural motifs: triangles, hub-and-spoke stars, shared-pivot bicliques.
    Motifs {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Minimum undirected degree for a hub-and-spoke star (default 3, range 2..=10000).
        #[arg(long)]
        min_star_degree: Option<usize>,
        /// Minimum shared common neighbors for a biclique motif (default 2, range 2..=1000).
        #[arg(long)]
        min_shared_pivots: Option<usize>,
        /// Maximum motifs listed per family (default 50, range 1..=500).
        #[arg(long)]
        limit: Option<usize>,
        /// Marking ceiling (`tlp-clear` … `tlp-red`); redacts before analysis.
        #[arg(long)]
        max_marking: Option<String>,
        /// Valid-time as-of (RFC3339).
        #[arg(long)]
        as_of: Option<String>,
        /// Transaction-time ceiling (RFC3339).
        #[arg(long)]
        known_at: Option<String>,
    },
    /// Bounded simple cycle detection with canonical deduplication.
    Cycles {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Follow relationship direction only (default when `--undirected` is absent).
        #[arg(long, overrides_with = "undirected")]
        directed: bool,
        /// Treat relationships as undirected simple cycles of length ≥ 3.
        #[arg(long, overrides_with = "directed")]
        undirected: bool,
        /// Maximum cycle length (default 5, range 2..=8).
        #[arg(long)]
        max_len: Option<usize>,
        /// Maximum cycles to report (default 50, range 1..=500).
        #[arg(long)]
        limit: Option<usize>,
        /// Marking ceiling (`tlp-clear` … `tlp-red`); redacts before analysis.
        #[arg(long)]
        max_marking: Option<String>,
        /// Valid-time as-of (RFC3339).
        #[arg(long)]
        as_of: Option<String>,
        /// Transaction-time ceiling (RFC3339).
        #[arg(long)]
        known_at: Option<String>,
    },
    /// Bi-temporal ego-network diff for a seed entity.
    #[command(name = "ego-diff")]
    EgoDiff {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Seed entity (`E-n`, UUID, or exact value).
        entity: String,
        /// Start timestamp (RFC3339).
        #[arg(long)]
        from: String,
        /// End timestamp (RFC3339). Rejected when earlier than `--from`.
        #[arg(long)]
        to: String,
        /// Ego-network hop depth (default 2, range 1..=6).
        #[arg(long)]
        depth: Option<usize>,
        /// Temporal axis: `valid_time` (default) or `transaction_time`.
        #[arg(long = "as-of-axis")]
        as_of_axis: Option<String>,
        /// Shared transaction-time ceiling when axis is valid-time (RFC3339).
        #[arg(long)]
        known_at: Option<String>,
        /// Marking ceiling (`tlp-clear` … `tlp-red`); redacts before analysis.
        #[arg(long)]
        max_marking: Option<String>,
    },
    /// Create (or reuse) a relationship, optionally with a valid-time window.
    Link {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// From entity (`E-n`, UUID, or exact value).
        from: String,
        /// Relationship verb (`resolves_to`, …).
        kind: String,
        /// To entity (`E-n`, UUID, or exact value).
        to: String,
        /// Inclusive valid-from (RFC3339).
        #[arg(long)]
        valid_from: Option<String>,
        /// Inclusive valid-to (RFC3339).
        #[arg(long)]
        valid_to: Option<String>,
    },
    /// Set the valid-time window on an existing relationship (`R-n` or UUID).
    #[command(name = "set-validity")]
    SetValidity {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Relationship short ref (`R-1`) or UUID.
        relationship: String,
        /// Inclusive valid-from (RFC3339). Omit to clear.
        #[arg(long)]
        valid_from: Option<String>,
        /// Inclusive valid-to (RFC3339). Omit to clear.
        #[arg(long)]
        valid_to: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum ResolveCommand {
    /// Print scored merge suggestions. Never merges.
    Suggest { investigation: String },
    /// Store a pending PROPOSE_RESOLVE Action. Does not merge.
    Propose {
        investigation: String,
        /// Entity refs or UUIDs. First is the intended canonical.
        entities: Vec<String>,
        #[arg(long)]
        reason: Option<String>,
    },
    /// Merge entities (analyst action). First id is canonical.
    Merge {
        investigation: String,
        entities: Vec<String>,
        #[arg(long)]
        reason: Option<String>,
        /// Preview conflicts without writing a resolution bag.
        #[arg(long)]
        dry_run: bool,
    },
    /// Split a previously resolved bag.
    Unresolve {
        investigation: String,
        /// Canonical entity or resolution ref (`E-n` / `V-n`).
        target: String,
    },
    /// List immutable merge ledger rows (Active / Unmerged).
    Merges { investigation: String },
    /// Transactionally reverse one merge ledger row (safe unmerge).
    Unmerge {
        investigation: String,
        /// Merge ledger UUID.
        merge_id: String,
        #[arg(long)]
        reason: Option<String>,
    },
    /// Persist that two entities are not the same identity. Suppresses future suggestions.
    Reject {
        investigation: String,
        entity_a: String,
        entity_b: String,
        #[arg(long)]
        reason: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum MarkingCommand {
    /// Print the investigation marking (and object marking when `--entity` is set).
    Get {
        investigation: String,
        #[arg(long)]
        entity: Option<String>,
    },
    /// Set TLP:CLEAR / GREEN / AMBER / AMBER+STRICT / RED, or unmarked.
    Set {
        investigation: String,
        marking: String,
        #[arg(long)]
        entity: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum AuditCommand {
    /// Print the append-only audit log for an investigation.
    List {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Optional kind filter (`merge`, `accept`, `export`, `playbook`, `marking`).
        #[arg(long)]
        kind: Option<String>,
    },
    /// Verify the SHA-256 hash chain for one case, or every case when omitted.
    Verify {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum ReleaseCommand {
    /// Generate an Ed25519 signing keypair (private key `0600` + companion `.pub`).
    Keygen {
        /// Path for the private key JSON file.
        #[arg(short, long)]
        output: PathBuf,
        /// Operator label stored with the key (defaults to `operator`).
        #[arg(long, default_value = "operator")]
        label: String,
        /// Overwrite an existing key file.
        #[arg(long)]
        force: bool,
    },
    /// Sign a file or directory release artifact set.
    Sign {
        /// File or directory to attest (archive export, STIX, GraphML/CSV, HTML dossier, …).
        target: PathBuf,
        /// Private key JSON from `bastion release keygen`.
        #[arg(long)]
        key: PathBuf,
        /// Attestation output path. Defaults to `<dir>/release-attestation.json` or `<file>.attestation.json`.
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Investigation to anchor (`investigation_id` + `audit_chain_tip` + audit row).
        #[arg(long = "case")]
        case: Option<String>,
        /// Optional TLP ceiling recorded on the attestation (`tlp:green`, …).
        #[arg(long)]
        max_marking: Option<String>,
        /// Signer label override (defaults to the key label).
        #[arg(long)]
        label: Option<String>,
    },
    /// Verify a release attestation offline (no database / `--data-dir` required).
    Verify {
        /// File or directory that was signed.
        target: PathBuf,
        /// Path to `release-attestation.json` (or custom attestation).
        #[arg(long)]
        attestation: PathBuf,
        /// Trusted public key `.pub` file, or a 64-hex Ed25519 verifying key.
        #[arg(long = "public-key")]
        public_key: String,
        /// Allow unexpected extra files when verifying a directory (default: refuse).
        #[arg(long)]
        allow_extra_files: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum SourceCommand {
    /// Set or clear the NATO Admiralty grade on a source.
    Grade {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Source short ref (`S-1`) or UUID.
        source: String,
        /// Admiralty rating `A1`‥`F6` (omit with `--clear`).
        #[arg(required_unless_present = "clear")]
        rating: Option<String>,
        /// Clear any existing Admiralty grade.
        #[arg(long, conflicts_with = "rating")]
        clear: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum FindingCommand {
    /// Set or clear the NATO Admiralty grade on a finding.
    Grade {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Finding short ref (`F-1`) or UUID.
        finding: String,
        /// Admiralty rating `A1`‥`F6` (omit with `--clear`).
        #[arg(required_unless_present = "clear")]
        rating: Option<String>,
        /// Clear any existing Admiralty grade.
        #[arg(long, conflicts_with = "rating")]
        clear: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum AssertionCommand {
    /// Set or clear the NATO Admiralty grade on a property assertion.
    Grade {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Assertion UUID.
        assertion: String,
        /// Admiralty rating `A1`‥`F6` (omit with `--clear`).
        #[arg(required_unless_present = "clear")]
        rating: Option<String>,
        /// Clear any existing Admiralty grade.
        #[arg(long, conflicts_with = "rating")]
        clear: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum WatchCommand {
    /// Create a declarative watch rule on a case.
    #[command(group(
        ArgGroup::new("watch_condition")
            .required(true)
            .multiple(false)
            .args(["oql", "schema_violations", "bridges", "cycles", "cross_case_pivot"]),
    ))]
    Add {
        /// Rule name (unique enough for operators; trimmed, max 120 characters).
        #[arg(long)]
        name: String,
        /// Severity: info, low, medium, high, or critical.
        #[arg(long)]
        severity: String,
        /// OQL query; fires when match count is at least `--min`.
        #[arg(long)]
        oql: Option<String>,
        /// Minimum matches / violations / bridges / cycles / overlaps (default 1).
        #[arg(long)]
        min: Option<usize>,
        /// Fire when schema conformance reports at least `--min` violations.
        #[arg(long = "schema-violations")]
        schema_violations: bool,
        /// Fire when bridge detection finds at least `--min` cut-edges.
        #[arg(long)]
        bridges: bool,
        /// Fire when bounded cycle detection finds at least `--min` cycles.
        #[arg(long)]
        cycles: bool,
        /// Treat relationships as undirected when `--cycles` is set.
        #[arg(long)]
        undirected: bool,
        /// Maximum cycle length when `--cycles` is set (default 5, range 2..=8).
        #[arg(long = "max-len")]
        max_len: Option<usize>,
        /// Fire when cross-case pivot finds at least `--min` shared keys.
        #[arg(long = "cross-case-pivot")]
        cross_case_pivot: bool,
        /// Optional TLP ceiling for this rule (`tlp-green`, `TLP:AMBER`, …).
        #[arg(long)]
        max_marking: Option<String>,
        /// Investigation name, UUID, or unique UUID prefix.
        #[arg(long = "case")]
        case: Option<String>,
    },
    /// List watch rules for a case.
    List {
        /// Investigation name, UUID, or unique UUID prefix.
        #[arg(long = "case")]
        case: Option<String>,
    },
    /// Delete a watch rule.
    Remove {
        /// Watch rule UUID.
        rule_id: String,
        /// Investigation name, UUID, or unique UUID prefix.
        #[arg(long = "case")]
        case: Option<String>,
    },
    /// Evaluate enabled watch rules and persist new analytical alerts.
    Evaluate {
        /// Restrict evaluation to one rule UUID.
        #[arg(long)]
        rule: Option<String>,
        /// Auto-resolve open alerts whose condition no longer matches.
        #[arg(long = "auto-resolve")]
        auto_resolve: bool,
        /// Investigation name, UUID, or unique UUID prefix.
        #[arg(long = "case")]
        case: Option<String>,
    },
    /// Re-run a playbook's collect steps (watch set). Dry-run prints planned Actions.
    ///
    /// `--once` runs a single pass. `--interval` loops until Ctrl+C. Automations propose
    /// on changes; they do not silently write findings.
    Playbook {
        /// Bundled playbook id or YAML file.
        #[arg(long)]
        playbook: String,
        /// Case name or UUID. Created on run when the name is new; dry-run requires it to exist.
        #[arg(short, long)]
        investigation: Option<String>,
        /// Seed value of the playbook's type. Required when the case has no matching page.
        #[arg(long)]
        target: Option<String>,
        /// Print planned Actions without applying.
        #[arg(long)]
        dry_run: bool,
        /// Run one pass and exit (deterministic; used by tests).
        #[arg(long)]
        once: bool,
        /// Seconds between passes when looping (ignored with `--once` or `--dry-run`).
        #[arg(long)]
        interval: Option<u64>,
    },
}

#[derive(Debug, Subcommand)]
pub enum AlertsCommand {
    /// List alerts for a case.
    List {
        /// Filter by status: open, acknowledged, dismissed, or resolved.
        #[arg(long)]
        status: Option<String>,
        /// Investigation name, UUID, or unique UUID prefix.
        #[arg(long = "case")]
        case: Option<String>,
    },
    /// Acknowledge, dismiss, or resolve an alert.
    Triage {
        /// Alert UUID.
        alert_id: String,
        /// New status: acknowledged, dismissed, or resolved.
        #[arg(long)]
        status: String,
        /// Optional triage note.
        #[arg(long)]
        note: Option<String>,
        /// Investigation name, UUID, or unique UUID prefix.
        #[arg(long = "case")]
        case: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum ViewCommand {
    /// Persist an OQL query as a named view.
    Save {
        /// View name (unique per case).
        name: String,
        /// OQL expression to store.
        #[arg(long)]
        query: String,
        /// Optional description.
        #[arg(long, default_value = "")]
        description: String,
        /// Optional default TLP ceiling when the view is run.
        #[arg(long)]
        max_marking: Option<String>,
        /// Investigation name, UUID, or unique UUID prefix.
        #[arg(long = "case")]
        case: Option<String>,
    },
    /// List saved views for a case.
    List {
        /// Investigation name, UUID, or unique UUID prefix.
        #[arg(long = "case")]
        case: Option<String>,
    },
    /// Run a saved view (caller `--max-marking` cannot widen past the view default).
    Run {
        /// View name.
        name: String,
        /// Investigation name, UUID, or unique UUID prefix.
        #[arg(long = "case")]
        case: Option<String>,
        /// Valid-time as-of (RFC3339).
        #[arg(long)]
        as_of: Option<String>,
        /// Transaction-time ceiling (RFC3339); requires `--as-of`.
        #[arg(long)]
        known_at: Option<String>,
        /// Optional caller TLP ceiling (stricter of view default and this value wins).
        #[arg(long)]
        max_marking: Option<String>,
    },
    /// Delete a saved view.
    Delete {
        /// View name.
        name: String,
        /// Investigation name, UUID, or unique UUID prefix.
        #[arg(long = "case")]
        case: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum SchemaCommand {
    /// Show the case ontology schema (or report that none is configured).
    Show {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
    },
    /// Parse, validate, and persist a schema JSON document.
    Set {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Path to schema JSON, or `-` for stdin.
        #[arg(long = "file", short = 'f')]
        file: PathBuf,
    },
    /// Remove the custom ontology schema for a case.
    Clear {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
    },
    /// Run conformance validation against the stored schema (or an ad-hoc `--schema` file).
    Validate {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Optional schema JSON override (does not persist).
        #[arg(long = "schema")]
        schema: Option<PathBuf>,
        /// Strip records above this TLP ceiling before validation.
        #[arg(long)]
        max_marking: Option<String>,
        /// Valid-time as-of (RFC3339).
        #[arg(long)]
        as_of: Option<String>,
        /// Transaction-time ceiling (RFC3339); requires `--as-of`.
        #[arg(long)]
        known_at: Option<String>,
        /// Exit non-zero when violations are present.
        #[arg(long)]
        strict_exit: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum PivotCommand {
    /// Find every visible occurrence of a value across investigations.
    Lookup {
        /// Entity value to match (normalized per kind, e.g. `EXAMPLE.COM.` → `example.com`).
        value: String,
        /// Optional entity kind filter (`domain`, `ip`, …).
        #[arg(long)]
        kind: Option<String>,
        /// Strip records above this TLP ceiling before scanning (`tlp-green`, `TLP:AMBER`, …).
        #[arg(long)]
        max_marking: Option<String>,
    },
    /// Find entity keys shared across two or more investigations.
    Overlaps {
        /// Restrict to clusters that include this case (name, UUID, or unique prefix).
        #[arg(long = "case")]
        case: Option<String>,
        /// Optional entity kind filter (`domain`, `ip`, …).
        #[arg(long)]
        kind: Option<String>,
        /// Minimum distinct cases (default 2).
        #[arg(long)]
        min_cases: Option<usize>,
        /// Maximum clusters to return.
        #[arg(long)]
        limit: Option<usize>,
        /// Strip records above this TLP ceiling before scanning (`tlp-green`, `TLP:AMBER`, …).
        #[arg(long)]
        max_marking: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum HypothesisCommand {
    /// Add a competing hypothesis.
    Add {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Short title shown in lists and the ACH matrix.
        title: String,
        /// Longer statement of the theory.
        #[arg(long, default_value = "")]
        statement: String,
        /// Optional TLP marking (`tlp:amber`, …). Defaults to unmarked.
        #[arg(long)]
        marking: Option<String>,
    },
    /// List hypotheses for a case.
    List {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
    },
    /// Update hypothesis status (`open`, `supported`, `refuted`, `archived`).
    Status {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Hypothesis short ref (`H-1`) or UUID.
        hypothesis: String,
        /// New status.
        status: String,
    },
    /// Link evidence to a hypothesis with an ACH stance.
    Link {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Hypothesis short ref (`H-1`) or UUID.
        hypothesis: String,
        /// Evidence short ref (`S-1`, `F-2`, `E-3`, `C-1`, `N-1`) or UUID with `--kind`.
        evidence: String,
        /// ACH stance: `supports`, `refutes`, or `neutral`.
        #[arg(long)]
        stance: String,
        /// Evidence kind when `evidence` is a bare UUID (`source`, `finding`, `entity`, `event`, `note`).
        #[arg(long)]
        kind: Option<String>,
        /// Weight: `low`, `medium` (default), or `high`.
        #[arg(long, default_value = "medium")]
        weight: String,
        /// Short rationale for the link.
        #[arg(long, default_value = "")]
        rationale: String,
    },
    /// Print the ACH matrix (ranked hypotheses and diagnostic evidence).
    Matrix {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum TeamCommand {
    /// List members. Empty list means single-user owner.
    List { investigation: String },
    /// Add a member. The first add seeds the local identity as owner.
    Add {
        investigation: String,
        user_id: String,
        #[arg(long)]
        role: String,
    },
    /// Change a member's role.
    SetRole {
        investigation: String,
        user_id: String,
        #[arg(long)]
        role: String,
    },
    /// Remove a member. The last owner cannot be removed.
    Remove {
        investigation: String,
        user_id: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum ReviewCommand {
    /// Print pending Review items. Never writes.
    List {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
    },
    /// Accept a pending proposal (`X-n` or UUID). Requires `--yes` or an interactive y.
    Accept {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Proposal short reference (`X-1`) or full UUID. Exact match only; `X-1` does not select `X-10`.
        reference: String,
    },
    /// Reject a pending proposal (`X-n` or UUID). Requires `--yes` or an interactive y.
    Reject {
        /// Investigation name, UUID, or unique UUID prefix.
        investigation: String,
        /// Proposal short reference (`X-1`) or full UUID. Exact match only; `X-1` does not select `X-10`.
        reference: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum ThemeCommand {
    /// Print role swatches, a sample strip, and colour-blind ΔE.
    Preview {
        /// Theme name (`dark`, `light`, `mono`, `phosphor`, `amber`). Default: configured / auto.
        name: Option<String>,
        /// Stack all five built-in themes.
        #[arg(long)]
        all: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum PlaybookCommand {
    /// List bundled playbooks.
    List,
    /// Parse a playbook file or bundled id; print errors without writing.
    Validate {
        /// Bundled id or YAML file.
        file: String,
    },
    /// Run a playbook against a seed in an investigation.
    Run {
        /// Bundled id (`domain-infra`) or a YAML file.
        file: String,
        /// Case name or UUID. Created on run when the name is new; dry-run requires it to exist.
        #[arg(short, long)]
        investigation: Option<String>,
        /// Seed value of the playbook's type. Required when the case has no matching page.
        #[arg(long)]
        target: Option<String>,
        /// Print planned Actions without applying.
        #[arg(long)]
        dry_run: bool,
    },
}

struct Runtime {
    config: Config,
    paths: AppPaths,
    store: Store,
    _log: WorkerGuard,
}

impl Runtime {
    fn load(cli: &Cli) -> Result<Self> {
        let config_path = AppPaths::resolve_config_file(cli.config.as_deref())?;
        let loaded = Config::load_or_create(&config_path)?;
        let data_dir = AppPaths::resolve_data_dir(
            cli.data_dir.as_deref(),
            loaded.config.storage.data_dir.as_deref(),
        )?;
        let paths = AppPaths::new(loaded.path, data_dir);
        paths.ensure_dirs()?;
        let log =
            crate::logging::init(&paths, cli.debug).wrap_err("could not initialize logging")?;
        let mut store = Store::open(&paths.database())?;
        store.set_identity(crate::model::Identity::resolve(
            &loaded.config.identity.user_id,
            &loaded.config.identity.machine_name,
        ));
        if loaded.created {
            tracing::info!(path = %paths.config_file.display(), "wrote default config");
        }
        for warning in loaded.config.warnings() {
            tracing::warn!("{warning}");
        }
        Ok(Self {
            config: loaded.config,
            paths,
            store,
            _log: log,
        })
    }

    fn app(self) -> App {
        App::new(self.config, self.paths, self.store)
    }
}

/// User-facing CLI error without color-eyre `Location:` noise.
fn user_err(message: impl std::fmt::Display) -> color_eyre::eyre::Report {
    color_eyre::eyre::Report::msg(message.to_string())
}

/// Display-only rendering for CLI failures (no `Location:` section).
pub fn format_cli_error(error: &color_eyre::eyre::Report) -> String {
    let mut lines = Vec::new();
    for (index, cause) in error.chain().enumerate() {
        if index == 0 {
            lines.push(cause.to_string());
        } else {
            lines.push(format!("  {cause}"));
        }
    }
    lines.join("\n")
}

/// Parses argv and either launches the TUI or runs a one-shot command.
pub async fn run() -> Result<()> {
    run_with(Cli::parse()).await
}

/// Entry used by tests that parse argv themselves.
pub async fn run_with(mut cli: Cli) -> Result<()> {
    if crate::tui::env_os_int_plain() {
        cli.plain = true;
    }
    match cli.command {
        None => launch_tui(&cli, None).await,
        Some(Command::Open { ref name }) => {
            let name = name.clone();
            launch_tui(&cli, Some(name)).await
        }
        Some(Command::New {
            ref name,
            ref description,
        }) => {
            let runtime = Runtime::load(&cli)?;
            let investigation = runtime
                .store
                .create_investigation(name, description.as_deref().unwrap_or(""))?;
            InvestigationFiles::new(&runtime.paths, investigation.id).ensure()?;
            println!("Created {} ({})", investigation.name, investigation.id);
            drop(runtime);
            launch_tui(&cli, Some(investigation.id.to_string())).await
        }
        Some(Command::List) => list(&cli),
        Some(Command::Export {
            ref investigation,
            ref output,
            ref format,
            ref max_marking,
            ref as_of,
            ref known_at,
        }) => export(
            &cli,
            investigation,
            output.as_deref(),
            format,
            max_marking.as_deref(),
            as_of.as_deref(),
            known_at.as_deref(),
        ),
        Some(Command::Geojson {
            ref investigation,
            ref output,
        }) => geojson(&cli, investigation, output.as_deref()),
        Some(Command::Cooccur {
            ref investigation,
            window,
        }) => cooccur(&cli, investigation, window),
        Some(Command::Import { ref path, rename }) => import(&cli, path, rename),
        Some(Command::Collect {
            ref kind,
            ref target,
            ref investigation,
            ref collector,
        }) => {
            collect(
                &cli,
                kind,
                target.as_deref(),
                investigation.as_deref(),
                collector.as_deref(),
            )
            .await
        }
        Some(Command::Ingest {
            ref path,
            ref format,
            ref investigation,
            ref kind,
            ref map,
        }) => ingest_file(
            &cli,
            path,
            format.as_deref(),
            investigation.as_deref(),
            kind.as_deref(),
            map.as_deref(),
        ),
        Some(Command::Report {
            ref investigation,
            ref format,
            ref output,
            ref max_marking,
        }) => report(
            &cli,
            investigation,
            format,
            output.as_deref(),
            max_marking.as_deref(),
        ),
        Some(Command::Playbook { ref command }) => playbook_command(&cli, command).await,
        Some(Command::Watch { ref command }) => watch_dispatch(&cli, command).await,
        Some(Command::Alerts { ref command }) => alerts_command(&cli, command),
        Some(Command::Doctor) => doctor(&cli),
        Some(Command::Config) => show_config(&cli),
        Some(Command::Marking { ref command }) => marking_command(&cli, command),
        Some(Command::Team { ref command }) => team_command(&cli, command),
        Some(Command::Audit { ref command }) => match command {
            AuditCommand::List {
                investigation,
                kind,
            } => audit_list_command(&cli, investigation, kind.as_deref()),
            AuditCommand::Verify { investigation } => {
                audit_verify_command(&cli, investigation.as_deref())
            }
        },
        Some(Command::Release { ref command }) => release_command(&cli, command),
        Some(Command::Hypothesis { ref command }) => hypothesis_command(&cli, command),
        Some(Command::Source { ref command }) => source_command(&cli, command),
        Some(Command::Finding { ref command }) => finding_command(&cli, command),
        Some(Command::Assertion { ref command }) => assertion_command(&cli, command),
        Some(Command::Corroboration {
            ref investigation,
            ref max_marking,
            ref as_of,
            ref known_at,
        }) => corroboration_command(
            &cli,
            investigation,
            max_marking.as_deref(),
            as_of.as_deref(),
            known_at.as_deref(),
        ),
        Some(Command::Oql {
            ref query,
            ref case,
            ref as_of,
            ref known_at,
            ref max_marking,
        }) => oql_command(
            &cli,
            query,
            case.as_deref(),
            as_of.as_deref(),
            known_at.as_deref(),
            max_marking.as_deref(),
        ),
        Some(Command::View { ref command }) => view_command(&cli, command),
        Some(Command::Schema { ref command }) => schema_command(&cli, command),
        Some(Command::Pivot { ref command }) => pivot_command(&cli, command),
        Some(Command::Diff {
            ref investigation,
            ref from,
            ref to,
            ref base_source,
            ref head_source,
            ref collector,
            latest,
            ref max_marking,
            markdown,
        }) => diff_command(
            &cli,
            investigation,
            from.as_deref(),
            to.as_deref(),
            base_source.as_deref(),
            head_source.as_deref(),
            collector.as_deref(),
            latest,
            max_marking.as_deref(),
            markdown,
        ),
        Some(Command::Get {
            ref investigation,
            ref reference,
        }) => get_object_command(&cli, investigation, reference),
        Some(Command::Objects {
            ref investigation,
            ref kind,
        }) => objects_command(&cli, investigation, kind.as_deref()),
        Some(Command::SearchAround {
            ref investigation,
            ref seed,
            hops,
            ref kind,
            ref link,
            ref as_of,
            ref known_at,
        }) => search_around_command(
            &cli,
            investigation,
            seed,
            hops,
            kind.as_deref(),
            link.as_deref(),
            as_of.as_deref(),
            known_at.as_deref(),
        ),
        Some(Command::Graph { ref command }) => graph_command(&cli, command),
        Some(Command::Search {
            ref investigation,
            ref query,
            ref kind,
            limit,
            ref cursor,
        }) => search_command(
            &cli,
            investigation,
            query,
            kind.as_deref(),
            limit,
            cursor.as_deref(),
        ),
        Some(Command::Entity { ref command }) => entity_command(&cli, command),
        Some(Command::Resolve { ref command }) => resolve_command(&cli, command),
        Some(Command::Serve {
            ref bind,
            ref token,
            allow_non_loopback,
        }) => serve_command(&cli, bind.as_deref(), token.as_deref(), allow_non_loopback).await,
        Some(Command::Ui {
            ref bind,
            ref case,
            ref token,
            no_open,
            allow_non_loopback,
        }) => {
            ui_command(
                &cli,
                bind,
                case.as_deref(),
                token.as_deref(),
                no_open,
                allow_non_loopback,
            )
            .await
        }
        Some(Command::Bench { ref sizes }) => bench_command(&cli, sizes.as_deref()),
        Some(Command::Theme { ref command }) => theme_command(&cli, command),
        Some(Command::Case { ref investigation }) => case_command(&cli, investigation),
        Some(Command::Review { ref command }) => review_command(&cli, command),
        Some(Command::Jobs { ref investigation }) => jobs_command(&cli, investigation),
        Some(Command::Evidence { ref investigation }) => evidence_command(&cli, investigation),
        Some(Command::Tools) => tools_command(&cli),
    }
}

fn theme_command(cli: &Cli, command: &ThemeCommand) -> Result<()> {
    match command {
        ThemeCommand::Preview { name, all } => {
            let config = load_config_only(cli)?;
            let env = crate::tui::TerminalEnv::from_process();
            print!(
                "{}",
                crate::tui::render_preview(&config, &env, name.as_deref(), *all)?
            );
            Ok(())
        }
    }
}

/// Theme preview must not open the database or write a default config.
fn load_config_only(cli: &Cli) -> Result<Config> {
    let path = AppPaths::resolve_config_file(cli.config.as_deref())?;
    if path.exists() {
        Config::load(&path)
    } else {
        Ok(Config::default())
    }
}

async fn launch_tui(cli: &Cli, open: Option<String>) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let mut app = runtime.app();
    if cli.plain {
        app.apply_plain_mode();
    }
    let cold_start = open.is_none();
    if let Some(query) = open {
        let investigation = app.store.require_investigation(&query)?;
        app.open_investigation(investigation.id)?;
    } else {
        app.open_last_or_welcome()?;
    }
    if cold_start && std::io::IsTerminal::is_terminal(&std::io::stdout()) {
        let splash = app.workspace.as_ref().map(|workspace| {
            (
                workspace.investigation().name.clone(),
                workspace.investigation().marking.label().to_string(),
            )
        });
        if let Some((name, marking)) = splash {
            app.motion.start_splash(&name, &marking);
        }
    }
    crate::tui::run(&mut app).await
}

fn confirm_write(cli: &Cli, prompt: &str) -> Result<bool> {
    if cli.yes {
        return Ok(true);
    }
    if !std::io::IsTerminal::is_terminal(&std::io::stdin()) {
        return Err(user_err(format!(
            "{prompt} Refusing to write without --yes when stdin is not a TTY."
        )));
    }
    eprint!("{prompt} [y/N] ");
    let _ = std::io::Write::flush(&mut std::io::stderr());
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    let answer = line.trim();
    Ok(answer.eq_ignore_ascii_case("y") || answer.eq_ignore_ascii_case("yes"))
}

fn cli_theme(cli: &Cli) -> crate::tui::Theme {
    let mut config = load_config_only(cli).unwrap_or_default();
    let mut env = crate::tui::TerminalEnv::from_process();
    if cli.plain || !std::io::IsTerminal::is_terminal(&std::io::stdout()) {
        env.no_color = true;
    }
    if cli.plain {
        config.ui.ascii = true;
    }
    crate::tui::Theme::resolve(&config, &env)
}

fn list(cli: &Cli) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigations = runtime.store.list_investigations()?;
    if cli.json {
        return print_json(&investigations);
    }
    if investigations.is_empty() {
        println!("No investigations. Run `bastion new \"Example Corp\"` or launch `bastion`.");
        return Ok(());
    }
    println!(
        "{:<28} {:<8} {:<16} {:>5} {:>7} {:>8} {:>8}",
        "NAME", "ID", "MARKING", "PAGES", "SOURCES", "FINDINGS", "ENTITIES"
    );
    for summary in investigations {
        let id = summary.investigation.id.simple().to_string();
        println!(
            "{:<28} {:<8} {:<16} {:>5} {:>7} {:>8} {:>8}",
            truncate(&summary.investigation.name, 28, cli.plain),
            &id[..8.min(id.len())],
            summary.investigation.marking.label(),
            summary.page_count,
            summary.source_count,
            summary.finding_count,
            summary.entity_count
        );
    }
    Ok(())
}

fn export(
    cli: &Cli,
    query: &str,
    output: Option<&std::path::Path>,
    format: &str,
    max_marking: Option<&str>,
    as_of: Option<&str>,
    known_at: Option<&str>,
) -> Result<()> {
    let ceiling = parse_max_marking(max_marking)?;
    let as_of_query = parse_export_as_of(as_of, known_at)?;
    match format.trim().to_ascii_lowercase().as_str() {
        "archive" | "osint" | "" => {
            if as_of_query.is_some() {
                return Err(user_err(
                    "--as-of is not supported for archive export; use stix, graphml, csv, or html",
                ));
            }
            export_archive(cli, query, output, ceiling)
        }
        "geojson" | "geo" => {
            if as_of_query.is_some() {
                return Err(user_err(
                    "--as-of is not supported for geojson export; use stix, graphml, csv, or html",
                ));
            }
            geojson_with_ceiling(cli, query, output, ceiling)
        }
        "csv" => export_csv_pair(cli, query, output, ceiling, as_of_query),
        other => {
            let Some(format) = crate::export::ExportFormat::parse(other) else {
                return Err(user_err(format!(
                    "unknown export format {other:?}; use archive, geojson, stix, graphml, csv, csv-nodes, csv-edges, or html"
                )));
            };
            export_interoperability(cli, query, output, format, ceiling, as_of_query)
        }
    }
}

fn parse_export_as_of(
    as_of: Option<&str>,
    known_at: Option<&str>,
) -> Result<Option<TemporalQuery>> {
    let Some(as_of) = as_of else {
        if known_at.is_some() {
            return Err(user_err(
                "--known-at requires --as-of (transaction time is only meaningful with a valid-time)",
            ));
        }
        return Ok(None);
    };
    let valid_at = parse_rfc3339_arg(as_of, "--as-of")?;
    let known_at = parse_optional_rfc3339(known_at, "--known-at")?;
    Ok(Some(TemporalQuery::new(valid_at, known_at)))
}

fn parse_max_marking(value: Option<&str>) -> Result<Option<crate::model::Marking>> {
    match value {
        None => Ok(None),
        Some(raw) => crate::model::Marking::parse(raw)
            .map(Some)
            .map_err(user_err),
    }
}

fn export_archive(
    cli: &Cli,
    query: &str,
    output: Option<&std::path::Path>,
    max_marking: Option<crate::model::Marking>,
) -> Result<()> {
    let mut runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let data = runtime.store.load_investigation(investigation.id)?;
    let destination = match output {
        Some(path) => path.to_path_buf(),
        None => PathBuf::from(crate::exchange::suggested_export_name(&data)),
    };
    let files = runtime.paths.investigation_dir(investigation.id);
    let (manifest, redaction) = crate::exchange::export_investigation_with_ceiling(
        &mut runtime.store,
        investigation.id,
        &files,
        &destination,
        max_marking,
    )?;
    println!(
        "Exported {} to {}",
        investigation.name,
        manifest.parent().unwrap_or(&destination).display()
    );
    if let Some(manifest) = redaction {
        println!(
            "Redacted {} record(s) above {}",
            manifest.total_redacted,
            manifest.max_marking.label()
        );
    }
    Ok(())
}

fn geojson(cli: &Cli, query: &str, output: Option<&std::path::Path>) -> Result<()> {
    geojson_with_ceiling(cli, query, output, None)
}

fn geojson_with_ceiling(
    cli: &Cli,
    query: &str,
    output: Option<&std::path::Path>,
    max_marking: Option<crate::model::Marking>,
) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let data = runtime.store.load_investigation(investigation.id)?;
    let data = match max_marking {
        Some(ceiling) => crate::model::redact_investigation(&data, ceiling).0,
        None => data,
    };
    let collection = crate::model::geojson_collection(&data);
    let json = serde_json::to_string_pretty(&collection).wrap_err("could not serialize GeoJSON")?;
    let destination = match output {
        Some(path) => path.to_path_buf(),
        None => PathBuf::from(format!(
            "{}.geojson",
            crate::paths::sanitize_filename(&investigation.name)
        )),
    };
    crate::files::write_atomically(&destination, json.as_bytes())
        .wrap_err_with(|| format!("could not write {}", destination.display()))?;
    println!(
        "Wrote {} GeoJSON feature(s) to {}",
        collection.features.len(),
        destination.display()
    );
    Ok(())
}

fn cooccur(cli: &Cli, query: &str, window_hours: Option<u64>) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let data = runtime.store.load_investigation(investigation.id)?;
    let window = window_hours.map(parse_cooccur_window).transpose()?;
    let pairs = crate::model::co_occur(
        &data,
        &crate::model::CoOccurrenceQuery {
            entity_ids: Vec::new(),
            window,
        },
    );
    let workspace = crate::model::Workspace::new(data);
    let rows: Vec<serde_json::Value> = pairs
        .iter()
        .map(|pair| {
            let left = workspace
                .ref_of(pair.left)
                .map(|reference| reference.to_string())
                .unwrap_or_else(|| pair.left.to_string());
            let right = workspace
                .ref_of(pair.right)
                .map(|reference| reference.to_string())
                .unwrap_or_else(|| pair.right.to_string());
            serde_json::json!({
                "kind": pair.kind.as_str(),
                "left": left,
                "right": right,
                "left_id": pair.left,
                "right_id": pair.right,
                "evidence": pair.evidence,
            })
        })
        .collect();
    if cli.json {
        return print_json(&rows);
    }
    if pairs.is_empty() {
        println!("No co-occurring pairs.");
        return Ok(());
    }
    println!("{:<14} {:<8} {:<8} EVIDENCE", "KIND", "LEFT", "RIGHT");
    for row in &rows {
        println!(
            "{:<14} {:<8} {:<8} {}",
            row["kind"].as_str().unwrap_or(""),
            row["left"].as_str().unwrap_or(""),
            row["right"].as_str().unwrap_or(""),
            row["evidence"].as_str().unwrap_or("")
        );
    }
    Ok(())
}

fn import(cli: &Cli, path: &std::path::Path, rename: bool) -> Result<()> {
    let mut runtime = Runtime::load(cli)?;
    let data =
        crate::exchange::import_investigation(&mut runtime.store, path, &runtime.paths, rename)?;
    println!(
        "Imported {} ({})",
        data.investigation.name, data.investigation.id
    );
    Ok(())
}

async fn collect(
    cli: &Cli,
    kind_or_target: &str,
    target_arg: Option<&str>,
    investigation_query: Option<&str>,
    collector_id: Option<&str>,
) -> Result<()> {
    let mut runtime = Runtime::load(cli)?;
    let target = parse_target(kind_or_target, target_arg)?;
    let investigation = match investigation_query {
        Some(query) => match runtime.store.find_investigation(query)? {
            Some(found) => found,
            None if uuid::Uuid::parse_str(query).is_ok() => {
                return Err(user_err(format!(
                    "no investigation named {query:?}; run `bastion list` to see existing investigations"
                )));
            }
            None => {
                let created = runtime.store.create_investigation(query, "")?;
                InvestigationFiles::new(&runtime.paths, created.id).ensure()?;
                eprintln!("Created investigation {}", created.name);
                created
            }
        },
        None => match runtime.store.list_investigations()?.into_iter().next() {
            Some(summary) => summary.investigation,
            None => runtime.store.create_investigation(&target.value(), "")?,
        },
    };
    let files = InvestigationFiles::new(&runtime.paths, investigation.id);
    files.ensure()?;
    let page_kind = PageKind::from_target_kind(target.kind());
    let existing = runtime.store.load_investigation(investigation.id)?;
    let page = existing
        .pages
        .iter()
        .find(|page| page.target.as_deref() == Some(target.value().as_str()))
        .cloned();
    let page = match page {
        Some(page) => page,
        None => runtime.store.create_page(NewPage::new(
            investigation.id,
            &target.value(),
            page_kind,
            Some(&target.value()),
        ))?,
    };
    let tools = Arc::new(ToolRegistry::detect(&runtime.config.tools));
    let net = Arc::new(NetContext::new(&runtime.config.network).map_err(user_err)?);
    let registry = CollectorRegistry::from_config(&runtime.config);
    let collectors = if let Some(id) = collector_id {
        vec![
            registry
                .find(id)
                .ok_or_else(|| user_err(format!("unknown collector {id}")))?,
        ]
    } else {
        registry.defaults_for(target.kind(), &tools)
    };
    if collectors.is_empty() {
        return Err(user_err(format!(
            "no collectors available for {}",
            target.kind()
        )));
    }
    let theme = cli_theme(cli);
    println!(
        "Investigation {}  page {} ({})",
        investigation.name,
        page.title,
        page.kind.label()
    );
    let settings = CollectorSettings::from_config(&runtime.config);
    for collector in collectors {
        let job = JobContext::detached(true);
        let context = CollectorContext {
            net: Arc::clone(&net),
            files: files.clone(),
            tools: Arc::clone(&tools),
            cache_dir: runtime.paths.cache_dir(),
            settings: settings.clone(),
            job,
        };
        print!("{:<8} ", collector.label());
        match collector.collect(&target, &context).await {
            Ok(output) => {
                let summary = runtime.store.apply_batch(
                    ApplyContext {
                        investigation_id: investigation.id,
                        page_id: Some(page.id),
                        job_id: None,
                    },
                    &output.batch,
                )?;
                let text = if output.batch.summary.is_empty() {
                    summary.describe()
                } else {
                    output.batch.summary
                };
                println!("{}  {text}", theme.glyphs.done);
                for warning in output.warnings {
                    println!("         ! {warning}");
                }
            }
            Err(error) => println!("{}  {error}", theme.glyphs.failed),
        }
    }
    Ok(())
}

fn ingest_file(
    cli: &Cli,
    path: &std::path::Path,
    format: Option<&str>,
    investigation_query: Option<&str>,
    kind: Option<&str>,
    map: Option<&str>,
) -> Result<()> {
    let mut runtime = Runtime::load(cli)?;
    let format = match format {
        Some(value) => IngestFormat::parse(value)
            .ok_or_else(|| user_err(format!("unknown ingest format {value:?}")))?,
        None => guess_format(path).ok_or_else(|| {
            user_err(format!(
                "could not guess ingest format from {}; pass --format stix|misp|csv|json|batch",
                path.display()
            ))
        })?,
    };
    let max_bytes = runtime.config.collectors.max_ingest_bytes;
    let bytes = read_ingest_file(path, max_bytes).map_err(user_err)?;
    let mut mapping = map
        .map(ObservableMapping::parse)
        .transpose()
        .map_err(user_err)?
        .unwrap_or_default();
    if let Some(kind) = kind {
        mapping.default_kind =
            Some(crate::query::parse_entity_kind_filter(kind).map_err(user_err)?);
    }
    let origin = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("ingest")
        .to_string();
    let options = IngestOptions {
        mapping,
        origin: origin.clone(),
    };
    let report = ingest(format, &bytes, &options).map_err(user_err)?;
    let investigation = match investigation_query {
        Some(query) => match runtime.store.find_investigation(query)? {
            Some(found) => found,
            None if uuid::Uuid::parse_str(query).is_ok() => {
                return Err(user_err(format!(
                    "no investigation named {query:?}; run `bastion list` to see existing investigations"
                )));
            }
            None => {
                let created = runtime.store.create_investigation(query, "")?;
                InvestigationFiles::new(&runtime.paths, created.id).ensure()?;
                eprintln!("Created investigation {}", created.name);
                created
            }
        },
        None => match runtime.store.list_investigations()?.into_iter().next() {
            Some(summary) => summary.investigation,
            None => runtime
                .store
                .create_investigation(&format!("ingest-{origin}"), "")?,
        },
    };
    InvestigationFiles::new(&runtime.paths, investigation.id).ensure()?;
    let summary = runtime.store.apply_batch(
        ApplyContext {
            investigation_id: investigation.id,
            page_id: None,
            job_id: None,
        },
        &report.batch,
    )?;
    println!(
        "Ingested {} into {} - {}",
        path.display(),
        investigation.name,
        if report.batch.summary.is_empty() {
            summary.describe()
        } else {
            report.batch.summary.clone()
        }
    );
    for warning in report.warnings {
        println!("  ! {warning}");
    }
    Ok(())
}

fn report(
    cli: &Cli,
    query: &str,
    format: &str,
    output: Option<&std::path::Path>,
    max_marking: Option<&str>,
) -> Result<()> {
    let ceiling = parse_max_marking(max_marking)?;
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let data = runtime.store.load_investigation(investigation.id)?;
    let (workspace, redaction) = match ceiling {
        Some(marking) => {
            let (redacted, manifest) = crate::model::redact_investigation(&data, marking);
            (Workspace::new(redacted), Some(manifest))
        }
        None => (Workspace::new(data), None),
    };
    let files = InvestigationFiles::new(&runtime.paths, investigation.id);
    files.ensure()?;
    let blob = crate::report::write_report(&workspace, &files, format, redaction.as_ref())
        .map_err(user_err)?;
    let absolute = files
        .resolve(&blob.relative_path)
        .ok_or_else(|| user_err("unsafe report path"))?;
    if let Some(destination) = output {
        std::fs::copy(&absolute, destination)
            .wrap_err_with(|| format!("could not copy report to {}", destination.display()))?;
        println!("{}", destination.display());
    } else {
        println!("{}", absolute.display());
    }
    Ok(())
}

async fn playbook_command(cli: &Cli, command: &PlaybookCommand) -> Result<()> {
    match command {
        PlaybookCommand::List => {
            let mut rows = Vec::new();
            for id in bundled_ids() {
                let Some(playbook) = crate::playbook::bundled(id) else {
                    return Err(user_err(format!("bundled playbook {id} failed to parse")));
                };
                rows.push(serde_json::json!({
                    "id": playbook.id,
                    "name": playbook.name,
                    "description": playbook.description.trim(),
                    "seed": playbook.seed.kind.as_str(),
                    "steps": playbook.steps.len(),
                }));
            }
            if cli.json {
                return print_json(&rows);
            }
            println!("BUNDLED PLAYBOOKS");
            for row in &rows {
                println!(
                    "{:<16} {}",
                    row["id"].as_str().unwrap_or(""),
                    row["name"].as_str().unwrap_or("")
                );
                let description = row["description"].as_str().unwrap_or("");
                if !description.is_empty() {
                    println!("                 {description}");
                }
            }
            println!(
                "\nRun: bastion playbook run domain-infra --investigation NAME --target example.com"
            );
            Ok(())
        }
        PlaybookCommand::Validate { file } => {
            let playbook = load_playbook(file).map_err(user_err)?;
            println!(
                "ok  {} ({})  seed={}  {} step(s)",
                playbook.id,
                playbook.name,
                playbook.seed.kind,
                playbook.steps.len()
            );
            Ok(())
        }
        PlaybookCommand::Run {
            file,
            investigation,
            target,
            dry_run,
        } => {
            run_playbook_cli(
                cli,
                PlaybookCliOpts {
                    spec: file,
                    investigation: investigation.as_deref(),
                    target: target.as_deref(),
                    dry_run: *dry_run,
                    automation: false,
                    interval_seconds: None,
                },
            )
            .await
        }
    }
}

struct CtrlCGuard {
    token: CancellationToken,
    task: tokio::task::JoinHandle<()>,
}

impl CtrlCGuard {
    fn spawn() -> Self {
        let token = CancellationToken::new();
        let listener = token.clone();
        let task = tokio::spawn(async move {
            if tokio::signal::ctrl_c().await.is_ok() {
                listener.cancel();
            }
        });
        Self { token, task }
    }
}

impl Drop for CtrlCGuard {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn watch_dispatch(cli: &Cli, command: &WatchCommand) -> Result<()> {
    match command {
        WatchCommand::Playbook {
            playbook,
            investigation,
            target,
            dry_run,
            once,
            interval,
        } => {
            watch_command(
                cli,
                playbook,
                investigation.as_deref(),
                target.as_deref(),
                *dry_run,
                *once,
                *interval,
            )
            .await
        }
        WatchCommand::Add {
            name,
            severity,
            oql,
            min,
            schema_violations,
            bridges,
            cycles,
            undirected,
            max_len,
            cross_case_pivot,
            max_marking,
            case,
        } => watch_add_command(
            cli,
            name,
            severity,
            oql.as_deref(),
            *min,
            *schema_violations,
            *bridges,
            *cycles,
            *undirected,
            *max_len,
            *cross_case_pivot,
            max_marking.as_deref(),
            case.as_deref(),
        ),
        WatchCommand::List { case } => watch_list_command(cli, case.as_deref()),
        WatchCommand::Remove { rule_id, case } => {
            watch_remove_command(cli, rule_id, case.as_deref())
        }
        WatchCommand::Evaluate {
            rule,
            auto_resolve,
            case,
        } => watch_evaluate_command(cli, rule.as_deref(), *auto_resolve, case.as_deref()),
    }
}

fn alerts_command(cli: &Cli, command: &AlertsCommand) -> Result<()> {
    match command {
        AlertsCommand::List { status, case } => {
            alerts_list_command(cli, status.as_deref(), case.as_deref())
        }
        AlertsCommand::Triage {
            alert_id,
            status,
            note,
            case,
        } => alerts_triage_command(cli, alert_id, status, note.as_deref(), case.as_deref()),
    }
}

#[allow(clippy::too_many_arguments)]
fn watch_add_command(
    cli: &Cli,
    name: &str,
    severity: &str,
    oql: Option<&str>,
    min: Option<usize>,
    schema_violations: bool,
    bridges: bool,
    cycles: bool,
    undirected: bool,
    max_len: Option<usize>,
    cross_case_pivot: bool,
    max_marking: Option<&str>,
    case: Option<&str>,
) -> Result<()> {
    let mut runtime = Runtime::load(cli)?;
    let investigation = require_case(&runtime.store, case)?;
    let severity = WatchSeverity::parse(severity).map_err(user_err)?;
    let condition = parse_watch_condition(
        oql,
        min,
        schema_violations,
        bridges,
        cycles,
        undirected,
        max_len,
        cross_case_pivot,
    )?;
    let ceiling = parse_max_marking(max_marking)?;
    let rule = runtime
        .store
        .add_watch_rule(investigation.id, name, severity, condition, ceiling, true)
        .map_err(user_err)?;
    if cli.json {
        return print_json(&rule);
    }
    println!(
        "watch rule {} ({})  {}  {}",
        rule.name,
        rule.id,
        rule.severity,
        rule.condition.kind_key()
    );
    Ok(())
}

fn watch_list_command(cli: &Cli, case: Option<&str>) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = require_case(&runtime.store, case)?;
    let rules = runtime.store.list_watch_rules(investigation.id)?;
    if cli.json {
        return print_json(&rules);
    }
    if rules.is_empty() {
        println!("No watch rules.");
        return Ok(());
    }
    for rule in &rules {
        let marking = rule.max_marking.map(|value| value.as_str()).unwrap_or("-");
        println!(
            "{}\t{}\t{}\t{}\tmarking={}\tenabled={}",
            rule.id,
            rule.name,
            rule.severity,
            rule.condition.kind_key(),
            marking,
            rule.enabled
        );
    }
    Ok(())
}

fn watch_remove_command(cli: &Cli, rule_id: &str, case: Option<&str>) -> Result<()> {
    let mut runtime = Runtime::load(cli)?;
    let investigation = require_case(&runtime.store, case)?;
    let rule_id = parse_uuid_arg(rule_id, "rule id")?;
    let rule = runtime
        .store
        .remove_watch_rule(investigation.id, rule_id)
        .map_err(user_err)?;
    if cli.json {
        return print_json(&rule);
    }
    println!("removed watch rule {} ({})", rule.name, rule.id);
    Ok(())
}

fn watch_evaluate_command(
    cli: &Cli,
    rule: Option<&str>,
    auto_resolve: bool,
    case: Option<&str>,
) -> Result<()> {
    let mut runtime = Runtime::load(cli)?;
    let investigation = require_case(&runtime.store, case)?;
    let rule_id = match rule {
        Some(raw) => Some(parse_uuid_arg(raw, "--rule")?),
        None => None,
    };
    let report = crate::query::evaluate_watches_view(
        &mut runtime.store,
        investigation.id,
        rule_id,
        auto_resolve,
    )
    .map_err(user_err)?;
    if cli.json {
        return print_json(&report);
    }
    println!(
        "WATCH  evaluated={}  triggered={}  created={}  deduped={}  auto_resolved={}",
        report.evaluated_rules,
        report.triggered_rules,
        report.created_alerts,
        report.deduped_alerts,
        report.auto_resolved_alerts
    );
    for alert in &report.alerts {
        println!(
            "  {}  {}  {}  {}",
            alert.id, alert.status, alert.severity, alert.title
        );
    }
    Ok(())
}

fn alerts_list_command(cli: &Cli, status: Option<&str>, case: Option<&str>) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = require_case(&runtime.store, case)?;
    let status = match status {
        Some(raw) => Some(AlertStatus::parse(raw).map_err(user_err)?),
        None => None,
    };
    let alerts = runtime.store.list_alerts(investigation.id, status)?;
    if cli.json {
        return print_json(&alerts);
    }
    if alerts.is_empty() {
        println!("No alerts.");
        return Ok(());
    }
    for alert in &alerts {
        println!(
            "{}\t{}\t{}\t{}\t{}",
            alert.id, alert.status, alert.severity, alert.rule_name, alert.title
        );
    }
    Ok(())
}

fn alerts_triage_command(
    cli: &Cli,
    alert_id: &str,
    status: &str,
    note: Option<&str>,
    case: Option<&str>,
) -> Result<()> {
    let mut runtime = Runtime::load(cli)?;
    let investigation = require_case(&runtime.store, case)?;
    let alert_id = parse_uuid_arg(alert_id, "alert id")?;
    let status = AlertStatus::parse(status).map_err(user_err)?;
    let alert = runtime
        .store
        .triage_alert(investigation.id, alert_id, status, note)
        .map_err(user_err)?;
    if cli.json {
        return print_json(&alert);
    }
    println!("triaged alert {} to {}", alert.id, alert.status);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn parse_watch_condition(
    oql: Option<&str>,
    min: Option<usize>,
    schema_violations: bool,
    bridges: bool,
    cycles: bool,
    undirected: bool,
    max_len: Option<usize>,
    cross_case_pivot: bool,
) -> Result<WatchCondition> {
    let min = min.unwrap_or(1);
    if min < 1 {
        return Err(user_err("--min must be >= 1"));
    }
    if !cycles && (undirected || max_len.is_some()) {
        return Err(user_err("--undirected and --max-len require --cycles"));
    }
    if let Some(query) = oql {
        return Ok(WatchCondition::OqlMatchCount {
            query: query.to_string(),
            min_matches: min,
        });
    }
    if schema_violations {
        return Ok(WatchCondition::SchemaViolation {
            min_violations: min,
        });
    }
    if bridges {
        return Ok(WatchCondition::BridgeDetected { min_bridges: min });
    }
    if cycles {
        return Ok(WatchCondition::CycleDetected {
            directed: !undirected,
            max_cycle_len: max_len.unwrap_or(DEFAULT_MAX_CYCLE_LEN),
            min_cycles: min,
        });
    }
    if cross_case_pivot {
        return Ok(WatchCondition::CrossCasePivot { min_overlaps: min });
    }
    Err(user_err(
        "pass one of --oql, --schema-violations, --bridges, --cycles, or --cross-case-pivot",
    ))
}

fn parse_uuid_arg(raw: &str, label: &str) -> Result<Uuid> {
    Uuid::parse_str(raw.trim()).map_err(|_| user_err(format!("invalid {label} {raw:?}")))
}

async fn watch_command(
    cli: &Cli,
    playbook_spec: &str,
    investigation: Option<&str>,
    target: Option<&str>,
    dry_run: bool,
    once: bool,
    interval: Option<u64>,
) -> Result<()> {
    let interval = interval.map(parse_watch_interval).transpose()?;
    let mut runtime = Runtime::load(cli)?;
    let guard = CtrlCGuard::spawn();
    let cancel = guard.token.clone();
    loop {
        if cancel.is_cancelled() {
            eprintln!("watch cancelled");
            return Ok(());
        }
        match run_playbook_on(
            &mut runtime,
            PlaybookCliOpts {
                spec: playbook_spec,
                investigation,
                target,
                dry_run,
                automation: true,
                interval_seconds: interval.map(|seconds| seconds as i64),
            },
            Some(cancel.clone()),
        )
        .await
        {
            Ok(()) => {}
            Err(error) if error.to_string() == "cancelled" => {
                eprintln!("watch cancelled");
                return Ok(());
            }
            Err(error) => return Err(error),
        }
        let Some(seconds) = interval.filter(|_| !dry_run && !once) else {
            return Ok(());
        };
        tokio::select! {
            _ = cancel.cancelled() => {
                eprintln!("watch cancelled");
                return Ok(());
            }
            _ = tokio::time::sleep(crate::config::duration_from_secs(seconds.max(1))) => {}
        }
    }
}

struct PlaybookCliOpts<'a> {
    spec: &'a str,
    investigation: Option<&'a str>,
    target: Option<&'a str>,
    dry_run: bool,
    automation: bool,
    interval_seconds: Option<i64>,
}

async fn run_playbook_cli(cli: &Cli, opts: PlaybookCliOpts<'_>) -> Result<()> {
    let mut runtime = Runtime::load(cli)?;
    run_playbook_on(&mut runtime, opts, None).await
}

async fn run_playbook_on(
    runtime: &mut Runtime,
    opts: PlaybookCliOpts<'_>,
    cancel: Option<CancellationToken>,
) -> Result<()> {
    let PlaybookCliOpts {
        spec,
        investigation: investigation_query,
        target: target_arg,
        dry_run,
        automation,
        interval_seconds,
    } = opts;
    let playbook = load_playbook(spec).map_err(user_err)?;
    let investigation = resolve_investigation(
        runtime,
        investigation_query,
        &format!("{}-{}", playbook.id, playbook.seed.kind),
        !dry_run,
    )?;
    let seed = resolve_playbook_seed(runtime, investigation.id, &playbook, target_arg)?;
    let tools = Arc::new(ToolRegistry::detect(&runtime.config.tools));
    let owned_guard = cancel.is_none().then(CtrlCGuard::spawn);
    let cancel = cancel.unwrap_or_else(|| owned_guard.as_ref().expect("owned guard").token.clone());
    let job = JobContext::with_cancel(true, cancel);
    if dry_run {
        let mut plan =
            plan_playbook(&playbook, &seed, &tools, automation, &job).map_err(user_err)?;
        if let Ok(data) = runtime.store.load_investigation(investigation.id) {
            bind_resolve_plan(&mut plan, &data, &playbook);
        }
        println!("{}", plan.describe());
        return Ok(());
    }
    InvestigationFiles::new(&runtime.paths, investigation.id).ensure()?;
    refuse_if_playbook_busy(&runtime.store)?;
    let files = InvestigationFiles::new(&runtime.paths, investigation.id);
    let net = Arc::new(NetContext::new(&runtime.config.network).map_err(user_err)?);
    let registry = CollectorRegistry::from_config(&runtime.config);
    let settings = CollectorSettings::from_config(&runtime.config);
    let page = existing_or_create_page(runtime, investigation.id, &seed)?;
    let previous = runtime
        .store
        .find_automation(investigation.id, &playbook.id, &seed.value())?
        .and_then(|row| row.last_digest);
    let timestamp = now();
    let mut record = JobRecord {
        id: Uuid::new_v4(),
        investigation_id: Some(investigation.id),
        seq: 0,
        kind: format!("playbook:{}", playbook.id),
        label: playbook.name.clone(),
        description: format!("{} {}", playbook.id, seed.value()),
        status: JobStatus::Running,
        program: None,
        args: Vec::new(),
        created_at: timestamp,
        started_at: Some(timestamp),
        finished_at: None,
        progress: None,
        log: String::new(),
        stderr: String::new(),
        result: None,
        error: None,
        page_id: Some(page.id),
    };
    runtime.store.insert_job(&mut record)?;
    let context = CollectorContext {
        net,
        files,
        tools: Arc::clone(&tools),
        cache_dir: runtime.paths.cache_dir(),
        settings,
        job,
    };
    let result = execute(
        &mut runtime.store,
        &playbook,
        &seed,
        ApplyContext {
            investigation_id: investigation.id,
            page_id: Some(page.id),
            job_id: Some(record.id),
        },
        &registry,
        &context,
        ExecuteOptions {
            dry_run: false,
            automation,
            previous_digest: previous,
            interval_seconds,
        },
    )
    .await;
    record.finished_at = Some(now());
    match &result {
        Ok(output) => {
            record.status = JobStatus::Succeeded;
            record.result = Some(format!("{} pending proposal(s)", output.proposals.len()));
        }
        Err(error) if error.message == "cancelled" => {
            record.status = JobStatus::Cancelled;
            record.error = Some("cancelled".into());
        }
        Err(error) => {
            record.status = JobStatus::Failed;
            record.error = Some(error.message.clone());
        }
    }
    runtime.store.update_job(&record)?;
    let output = result.map_err(user_err)?;
    println!(
        "Playbook {} on {} {} - {}",
        playbook.id,
        seed.kind(),
        seed.value(),
        if output.batches.iter().any(|batch| !batch.summary.is_empty()) {
            output
                .batches
                .iter()
                .find(|batch| !batch.summary.is_empty())
                .map(|batch| batch.summary.clone())
                .unwrap_or_else(|| format!("{} proposal(s) pending", output.proposals.len()))
        } else {
            format!("{} proposal(s) pending", output.proposals.len())
        }
    );
    for warning in output.warnings {
        println!("  ! {warning}");
    }
    for proposal in &output.proposals {
        println!("  pending  {}", proposal.summary());
    }
    Ok(())
}

fn refuse_if_playbook_busy(store: &Store) -> Result<()> {
    if store.active_playbook_job_count()? >= MAX_CONCURRENT_PLAYBOOK_JOBS {
        return Err(user_err(
            "a playbook is already running; nested playbooks are refused",
        ));
    }
    Ok(())
}

fn resolve_investigation(
    runtime: &mut Runtime,
    query: Option<&str>,
    fallback_name: &str,
    create: bool,
) -> Result<crate::model::Investigation> {
    match query {
        Some(query) => match runtime.store.find_investigation(query)? {
            Some(found) => Ok(found),
            None if create && uuid::Uuid::parse_str(query).is_err() => {
                let created = runtime.store.create_investigation(query, "")?;
                InvestigationFiles::new(&runtime.paths, created.id).ensure()?;
                eprintln!("Created investigation {}", created.name);
                Ok(created)
            }
            None => Err(user_err(format!(
                "no investigation named {query:?}; run `bastion list` to see existing investigations"
            ))),
        },
        None => match runtime.store.list_investigations()?.into_iter().next() {
            Some(summary) => Ok(summary.investigation),
            None if create => Ok(runtime.store.create_investigation(fallback_name, "")?),
            None => Err(user_err(
                "no investigation exists; create one before --dry-run",
            )),
        },
    }
}

fn resolve_playbook_seed(
    runtime: &mut Runtime,
    investigation_id: uuid::Uuid,
    playbook: &crate::model::Playbook,
    target_arg: Option<&str>,
) -> Result<Target> {
    if let Some(value) = target_arg {
        return Target::parse(playbook.seed.kind, value).map_err(user_err);
    }
    let data = runtime.store.load_investigation(investigation_id)?;
    if let Some(page) = data.pages.iter().find(|page| {
        page.target.is_some() && PageKind::from_target_kind(playbook.seed.kind) == page.kind
    }) && let Some(target) = page.collection_target()
    {
        return Ok(target);
    }
    Err(user_err(format!(
        "playbook {} needs a {} seed; pass --target",
        playbook.id, playbook.seed.kind
    )))
}

fn existing_or_create_page(
    runtime: &mut Runtime,
    investigation_id: uuid::Uuid,
    seed: &Target,
) -> Result<crate::model::Page> {
    let data = runtime.store.load_investigation(investigation_id)?;
    if let Some(page) = data
        .pages
        .iter()
        .find(|page| page.target.as_deref() == Some(seed.value().as_str()))
    {
        return Ok(page.clone());
    }
    runtime.store.create_page(NewPage::new(
        investigation_id,
        &seed.value(),
        PageKind::from_target_kind(seed.kind()),
        Some(&seed.value()),
    ))
}

fn marking_command(cli: &Cli, command: &MarkingCommand) -> Result<()> {
    match command {
        MarkingCommand::Get {
            investigation,
            entity,
        } => {
            let runtime = Runtime::load(cli)?;
            let investigation = runtime.store.require_investigation(investigation)?;
            if let Some(query) = entity {
                let data = runtime.store.load_investigation(investigation.id)?;
                let workspace = Workspace::new(data);
                let entity_id = resolve_entity_query(&workspace, query)?;
                let entity = workspace
                    .entity(entity_id)
                    .ok_or_else(|| user_err(format!("unknown entity {query}")))?;
                if cli.json {
                    return print_json(&serde_json::json!({
                        "investigation": investigation.name,
                        "ref": entity.short_ref().to_string(),
                        "name": entity.display_name(),
                        "marking": entity.marking().label(),
                    }));
                }
                println!(
                    "{} {}  {}",
                    entity.short_ref(),
                    entity.display_name(),
                    entity.marking().label()
                );
            } else if cli.json {
                return print_json(&serde_json::json!({
                    "investigation": investigation.name,
                    "marking": investigation.marking.label(),
                }));
            } else {
                println!("{}  {}", investigation.name, investigation.marking.label());
            }
            Ok(())
        }
        MarkingCommand::Set {
            investigation,
            marking,
            entity,
        } => {
            let mut runtime = Runtime::load(cli)?;
            let investigation = runtime.store.require_investigation(investigation)?;
            let parsed = Marking::parse(marking).map_err(user_err)?;
            if let Some(query) = entity {
                let data = runtime.store.load_investigation(investigation.id)?;
                let workspace = Workspace::new(data);
                let entity_id = resolve_entity_query(&workspace, query)?;
                workspace
                    .entity(entity_id)
                    .ok_or_else(|| user_err(format!("unknown entity {query}")))?;
                runtime.store.set_entity_marking(entity_id, parsed)?;
                println!("Set object marking to {}", parsed.label());
            } else {
                runtime.store.set_marking(investigation.id, parsed)?;
                println!("Set {} to {}", investigation.name, parsed.label());
            }
            Ok(())
        }
    }
}

fn team_command(cli: &Cli, command: &TeamCommand) -> Result<()> {
    match command {
        TeamCommand::List { investigation } => {
            let runtime = Runtime::load(cli)?;
            let investigation = runtime.store.require_investigation(investigation)?;
            let members = runtime.store.list_members(investigation.id)?;
            let role = runtime.store.role_for(investigation.id)?;
            if cli.json {
                return print_json(&serde_json::json!({
                    "investigation": investigation.name,
                    "identity": runtime.store.identity().user_id,
                    "role": role.as_str(),
                    "members": members,
                }));
            }
            println!(
                "{}  local identity {} ({})",
                investigation.name,
                runtime.store.identity().user_id,
                role.as_str()
            );
            if members.is_empty() {
                println!("(no members; single-user owner)");
                return Ok(());
            }
            for member in members {
                println!(
                    "  {:<16}  {:<8}  added by {}",
                    member.user_id,
                    member.role.as_str(),
                    member.added_by
                );
            }
            Ok(())
        }
        TeamCommand::Add {
            investigation,
            user_id,
            role,
        } => {
            let mut runtime = Runtime::load(cli)?;
            let investigation = runtime.store.require_investigation(investigation)?;
            let role = Role::parse(role).map_err(user_err)?;
            runtime.store.add_member(investigation.id, user_id, role)?;
            println!("Added {user_id} as {}", role.as_str());
            Ok(())
        }
        TeamCommand::SetRole {
            investigation,
            user_id,
            role,
        } => {
            let mut runtime = Runtime::load(cli)?;
            let investigation = runtime.store.require_investigation(investigation)?;
            let role = Role::parse(role).map_err(user_err)?;
            runtime
                .store
                .set_member_role(investigation.id, user_id, role)?;
            println!("Set {user_id} to {}", role.as_str());
            Ok(())
        }
        TeamCommand::Remove {
            investigation,
            user_id,
        } => {
            let mut runtime = Runtime::load(cli)?;
            let investigation = runtime.store.require_investigation(investigation)?;
            runtime.store.remove_member(investigation.id, user_id)?;
            println!("Removed {user_id}");
            Ok(())
        }
    }
}

fn case_command(cli: &Cli, query: &str) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let mut app = runtime.app();
    if cli.plain {
        app.apply_plain_mode();
    }
    app.open_investigation(investigation.id)?;
    let home = app.case_home();
    if cli.json {
        return print_json(&serde_json::json!({
            "investigation": investigation.name,
            "empty": home.is_empty,
            "targets": home.targets.iter().map(|target| serde_json::json!({
                "kind": target.kind_tag().trim(),
                "value": target.value,
                "sources": target.source_count,
                "never_collected": target.never_collected,
                "running": target.running,
            })).collect::<Vec<_>>(),
            "entities": home.entities,
            "findings": home.findings,
            "next": home.next.iter().map(|item| serde_json::json!({
                "label": item.label,
                "hint": item.hint,
            })).collect::<Vec<_>>(),
        }));
    }
    let theme = cli_theme(cli);
    println!("CASE  {}", investigation.name);
    println!("TARGETS");
    if home.targets.is_empty() {
        println!("  {}  No targets yet. n new target", theme.glyphs.external);
    }
    for target in &home.targets {
        let glyph = target
            .provenance
            .map(|provenance| theme.glyphs.provenance(provenance).to_string())
            .unwrap_or_else(|| theme.glyphs.dash().to_string());
        println!(
            "  {} {:<22} {glyph} {}  {}",
            target.kind_tag(),
            truncate(&target.value, 22, cli.plain),
            target.source_count,
            App::case_target_status_label(target, theme.glyphs.ascii)
        );
    }
    println!("AT A GLANCE");
    println!(
        "  {} entities   {}",
        home.entities.total,
        format_glance_buckets(&home.entities, &theme)
    );
    println!(
        "  {} findings   {}",
        home.findings.total,
        format_glance_buckets(&home.findings, &theme)
    );
    println!("NEXT");
    if home.next.is_empty() {
        println!("  Case is current.");
    }
    for item in &home.next {
        println!("  {}  {}", item.label, item.hint);
    }
    Ok(())
}

fn review_command(cli: &Cli, command: &ReviewCommand) -> Result<()> {
    match command {
        ReviewCommand::List { investigation } => review_list(cli, investigation),
        ReviewCommand::Accept {
            investigation,
            reference,
        } => review_decide(cli, investigation, reference, true),
        ReviewCommand::Reject {
            investigation,
            reference,
        } => review_decide(cli, investigation, reference, false),
    }
}

fn review_list(cli: &Cli, query: &str) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let mut app = runtime.app();
    if cli.plain {
        app.apply_plain_mode();
    }
    app.open_investigation(investigation.id)?;
    app.open_review_lane();
    let items = app.listed_review_items();
    if cli.json {
        return print_json(
            &items
                .iter()
                .map(|item| {
                    serde_json::json!({
                        "title": item.title,
                        "group": item.group,
                        "kind": item.kind.as_str(),
                        "short_ref": item.short_ref,
                        "proposal_id": item.proposal_id.map(|id| id.to_string()),
                        "writable": item.is_writable(),
                        "ai": item.is_ai(),
                        "missing_citation": item.has_missing_citation(),
                    })
                })
                .collect::<Vec<_>>(),
        );
    }
    let theme = cli_theme(cli);
    if items.is_empty() {
        println!("Review is empty. Agent, playbook, and merge proposals land here.");
        return Ok(());
    }
    let sep = if theme.glyphs.ascii { "-" } else { "·" };
    println!("REVIEW  AI proposes only {sep} nothing is written until you accept");
    for item in &items {
        let mark = if item.is_writable() {
            format!("{}?", theme.glyphs.ai)
        } else {
            theme.glyphs.ai.to_string()
        };
        println!("  {mark} {}  {}", item.group, item.title);
    }
    Ok(())
}

fn review_decide(cli: &Cli, query: &str, reference: &str, accept: bool) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let mut app = runtime.app();
    if cli.plain {
        app.apply_plain_mode();
    }
    app.open_investigation(investigation.id)?;
    app.open_review_lane();
    let items = app.listed_review_items();
    let index = items
        .iter()
        .position(|item| item.matches_reference(reference));
    let Some(index) = index else {
        return Err(user_err(format!("no Review item {reference}")));
    };
    let item = &items[index];
    review_write_guard(item, accept)?;
    let prompt = review_confirm_prompt(item, accept);
    if !confirm_write(cli, &prompt)? {
        return Err(user_err("cancelled; nothing written"));
    }
    let written_as = item.written_as;
    app.selected = index;
    if accept {
        app.review_armed = true;
        app.dispatch(crate::app::Action::Accept)?;
        println!("{}", review_accepted_copy(written_as, app.config.ui.ascii));
    } else {
        app.dispatch(crate::app::Action::Reject)?;
        println!("Rejected {reference}.");
    }
    Ok(())
}

fn review_write_guard(item: &crate::app::review::ReviewItem, accept: bool) -> Result<()> {
    if accept && !item.is_writable() {
        return Err(user_err(
            "that Review row is transcript only; nothing to accept",
        ));
    }
    if accept && item.has_missing_citation() {
        return Err(user_err(
            "a citation points at a missing source; acceptance is blocked",
        ));
    }
    Ok(())
}

fn review_confirm_prompt(item: &crate::app::review::ReviewItem, accept: bool) -> String {
    if !accept {
        return format!("Reject {:?}?", item.title);
    }
    match item.written_as {
        Some(crate::model::Provenance::Agent) => format!(
            "Accept AI item {:?}? It keeps agent provenance.",
            item.title
        ),
        Some(crate::model::Provenance::Analyst) => {
            format!("Accept {:?}? It keeps analyst provenance.", item.title)
        }
        Some(other) => format!(
            "Accept {:?}? It keeps {} provenance.",
            item.title,
            other.as_str()
        ),
        None => format!("Accept {:?}?", item.title),
    }
}

fn review_accepted_copy(written_as: Option<crate::model::Provenance>, ascii: bool) -> String {
    let glyph = if ascii { "*" } else { "◆" };
    match written_as {
        Some(crate::model::Provenance::Agent) => {
            format!("Accepted. AI items keep {glyph} agent provenance.")
        }
        Some(crate::model::Provenance::Analyst) => "Accepted. Analyst provenance kept.".into(),
        Some(other) => format!("Accepted. {} provenance kept.", other.as_str()),
        None => "Accepted.".into(),
    }
}

fn jobs_command(cli: &Cli, query: &str) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let data = runtime.store.load_investigation(investigation.id)?;
    if cli.json {
        return print_json(&data.jobs);
    }
    let theme = cli_theme(cli);
    if data.jobs.is_empty() {
        println!("No jobs.");
        return Ok(());
    }
    for job in &data.jobs {
        let mark = job.status.symbol(theme.glyphs.ascii);
        println!(
            "{} {}  {}  {}",
            mark,
            job.short_ref(),
            job.label,
            job.status.as_str()
        );
    }
    Ok(())
}

fn evidence_command(cli: &Cli, query: &str) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let data = runtime.store.load_investigation(investigation.id)?;
    if cli.json {
        return print_json(&serde_json::json!({
            "findings": data.findings,
            "sources": data.sources.iter().map(|source| serde_json::json!({
                "ref": source.short_ref().to_string(),
                "title": source.title,
                "provenance": source.provenance.as_str(),
            })).collect::<Vec<_>>(),
        }));
    }
    let theme = cli_theme(cli);
    println!("EVIDENCE");
    for finding in &data.findings {
        println!(
            "  F  {}  {}  {}",
            theme.glyphs.provenance(finding.provenance),
            finding.short_ref(),
            finding.title
        );
    }
    for source in &data.sources {
        println!(
            "  S  {}  {}  {}",
            theme.glyphs.provenance(source.provenance),
            source.short_ref(),
            source.title
        );
    }
    if data.findings.is_empty() && data.sources.is_empty() {
        println!("  No evidence yet.");
    }
    Ok(())
}

fn tools_command(cli: &Cli) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let app = runtime.app();
    let theme = cli_theme(cli);
    let rows: Vec<serde_json::Value> = app
        .tools
        .tools()
        .iter()
        .map(|entry| {
            let refused = entry.definition.activity == crate::tools::Activity::Active;
            serde_json::json!({
                "name": entry.definition.name,
                "activity": entry.definition.activity.as_str(),
                "refused": refused,
                "available": entry.is_available(),
            })
        })
        .collect();
    if cli.json {
        return print_json(&rows);
    }
    for entry in app.tools.tools() {
        let refused = entry.definition.activity == crate::tools::Activity::Active;
        let mark = if refused {
            theme.glyphs.refused
        } else if entry.is_available() {
            theme.glyphs.done
        } else {
            theme.glyphs.missing()
        };
        let status = if refused {
            format!(
                "active  refused: {}",
                entry
                    .problem
                    .as_deref()
                    .unwrap_or("Bastion observes public information only")
            )
        } else if entry.is_available() {
            "passive".into()
        } else {
            "missing".into()
        };
        println!("{mark}  {:<16}  {status}", entry.definition.name);
    }
    Ok(())
}

fn audit_list_command(cli: &Cli, query: &str, kind: Option<&str>) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let filter = kind.map(AuditKind::parse).transpose().map_err(user_err)?;
    let entries = runtime.store.list_audit(investigation.id)?;
    let filtered: Vec<_> = entries
        .into_iter()
        .filter(|entry| filter.is_none_or(|kind| entry.kind == kind))
        .collect();
    if cli.json {
        return print_json(&filtered);
    }
    if filtered.is_empty() {
        println!("No audit events.");
        return Ok(());
    }
    for entry in filtered {
        println!(
            "{}  {}  {}@{}  {}",
            entry.short_ref(),
            entry.occurred_at.to_rfc3339(),
            entry.actor,
            entry.machine,
            entry.summary
        );
    }
    Ok(())
}

fn audit_verify_command(cli: &Cli, query: Option<&str>) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    if let Some(query) = query {
        let investigation = runtime.store.require_investigation(query)?;
        let report = runtime.store.verify_audit(investigation.id)?;
        if cli.json {
            return print_json(&serde_json::json!({
                "investigation_id": investigation.id,
                "name": investigation.name,
                "valid": report.valid,
                "entry_count": report.entry_count,
                "head_hash": report.head_hash,
                "first_broken_index": report.first_broken_index,
                "error": report.error,
            }));
        }
        println!(
            "{}  entries={}  head={}  {}",
            investigation.name,
            report.entry_count,
            if report.head_hash.is_empty() {
                "-"
            } else {
                &report.head_hash
            },
            if report.valid { "valid" } else { "INVALID" }
        );
        if let Some(error) = &report.error {
            eprintln!("{error}");
        }
        if !report.valid {
            return Err(user_err("audit chain verification failed"));
        }
        return Ok(());
    }
    let reports = runtime.store.verify_all_audit_chains()?;
    if cli.json {
        let rows: Vec<_> = reports
            .iter()
            .map(|(id, name, report)| {
                serde_json::json!({
                    "investigation_id": id,
                    "name": name,
                    "valid": report.valid,
                    "entry_count": report.entry_count,
                    "head_hash": report.head_hash,
                    "first_broken_index": report.first_broken_index,
                    "error": report.error,
                })
            })
            .collect();
        print_json(&rows)?;
    } else if reports.is_empty() {
        println!("No investigations.");
    } else {
        for (_id, name, report) in &reports {
            println!(
                "{name}  entries={}  head={}  {}",
                report.entry_count,
                if report.head_hash.is_empty() {
                    "-"
                } else {
                    &report.head_hash
                },
                if report.valid { "valid" } else { "INVALID" }
            );
            if let Some(error) = &report.error {
                eprintln!("{name}: {error}");
            }
        }
    }
    if reports.iter().any(|(_, _, report)| !report.valid) {
        return Err(user_err("audit chain verification failed"));
    }
    Ok(())
}

fn release_command(cli: &Cli, command: &ReleaseCommand) -> Result<()> {
    match command {
        ReleaseCommand::Keygen {
            output,
            label,
            force,
        } => release_keygen_command(cli, output, label, *force),
        ReleaseCommand::Sign {
            target,
            key,
            output,
            case,
            max_marking,
            label,
        } => release_sign_command(
            cli,
            target,
            key,
            output.as_deref(),
            case.as_deref(),
            max_marking.as_deref(),
            label.as_deref(),
        ),
        ReleaseCommand::Verify {
            target,
            attestation,
            public_key,
            allow_extra_files,
        } => release_verify_command(cli, target, attestation, public_key, *allow_extra_files),
    }
}

fn release_keygen_command(
    cli: &Cli,
    output: &std::path::Path,
    label: &str,
    force: bool,
) -> Result<()> {
    let (public_path, public) =
        crate::model::generate_keypair(output, label, force).map_err(user_err)?;
    if cli.json {
        return print_json(&serde_json::json!({
            "public_key_path": public_path.display().to_string(),
            "private_key_path": output.display().to_string(),
            "label": public.label,
            "public_key_hex": public.public_key_hex,
            "key_fingerprint": public.key_fingerprint,
            "algorithm": public.algorithm,
        }));
    }
    println!("public key   {}", public_path.display());
    println!("fingerprint  {}", public.key_fingerprint);
    println!("label        {}", public.label);
    Ok(())
}

fn release_sign_command(
    cli: &Cli,
    target: &std::path::Path,
    key_path: &std::path::Path,
    output: Option<&std::path::Path>,
    case: Option<&str>,
    max_marking: Option<&str>,
    label: Option<&str>,
) -> Result<()> {
    let private = crate::model::load_private_key(key_path).map_err(user_err)?;
    let attestation_path = output
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| crate::model::default_attestation_path(target));
    let marking = parse_max_marking(max_marking)?;
    let mut options = crate::model::SignOptions {
        signer_label: label.unwrap_or("").to_string(),
        investigation_id: None,
        max_marking: marking,
        audit_chain_tip: None,
        signed_at: None,
    };
    let mut runtime = if case.is_some() {
        Some(Runtime::load(cli)?)
    } else {
        None
    };
    if let Some(case_query) = case {
        let runtime = runtime.as_mut().expect("runtime");
        let investigation = runtime.store.require_investigation(case_query)?;
        let (head, _count) = runtime.store.audit_chain_meta(investigation.id)?;
        options.investigation_id = Some(investigation.id);
        options.audit_chain_tip = if head.is_empty() { None } else { Some(head) };
    }
    let attestation = crate::model::sign_target(target, &private, options, &attestation_path)
        .map_err(user_err)?;
    if let (Some(runtime), Some(_)) = (runtime.as_mut(), case) {
        let investigation_id = attestation
            .investigation_id
            .ok_or_else(|| user_err("signed attestation missing investigation_id"))?;
        let mut details = crate::model::Fields::new();
        details.push("manifest_sha256", attestation.manifest_sha256.clone());
        details.push("key_fingerprint", attestation.key_fingerprint.clone());
        details.push("signer_label", attestation.signer_label.clone());
        details.push("file_count", attestation.files.len().to_string());
        details.push("attestation_path", attestation_path.display().to_string());
        if let Some(marking) = attestation.max_marking {
            details.push("max_marking", marking.as_str());
        }
        runtime
            .store
            .record_release_signed(investigation_id, details)?;
    }
    if cli.json {
        return print_json(&serde_json::json!({
            "attestation_path": attestation_path.display().to_string(),
            "manifest_sha256": attestation.manifest_sha256,
            "key_fingerprint": attestation.key_fingerprint,
            "signer_label": attestation.signer_label,
            "file_count": attestation.files.len(),
            "investigation_id": attestation.investigation_id,
            "audit_chain_tip": attestation.audit_chain_tip,
            "max_marking": attestation.max_marking.map(|marking| marking.as_str()),
        }));
    }
    println!("attestation  {}", attestation_path.display());
    println!("manifest     {}", attestation.manifest_sha256);
    println!("fingerprint  {}", attestation.key_fingerprint);
    println!("files        {}", attestation.files.len());
    Ok(())
}

fn release_verify_command(
    cli: &Cli,
    target: &std::path::Path,
    attestation_path: &std::path::Path,
    public_key: &str,
    allow_extra_files: bool,
) -> Result<()> {
    let attestation = crate::model::load_attestation(attestation_path).map_err(user_err)?;
    let trusted = crate::model::load_trusted_public_key(public_key).map_err(user_err)?;
    let report = crate::model::verify_target(
        target,
        &attestation,
        &trusted,
        crate::model::VerifyOptions {
            strict_files: !allow_extra_files,
        },
        Some(attestation_path),
    );
    if cli.json {
        print_json(&report)?;
        if !report.valid {
            return Err(user_err("release attestation verification failed"));
        }
        return Ok(());
    }
    println!(
        "{}  fingerprint={}  signer={}  files={}",
        if report.valid { "valid" } else { "INVALID" },
        report.key_fingerprint,
        report.signer_label,
        report.files_verified
    );
    for issue in &report.issues {
        match issue {
            crate::model::VerificationIssue::HashMismatch {
                relative_path,
                expected,
                actual,
            } => eprintln!("hash_mismatch  {relative_path}  expected={expected}  actual={actual}"),
            crate::model::VerificationIssue::MissingFile { relative_path } => {
                eprintln!("missing_file  {relative_path}")
            }
            crate::model::VerificationIssue::UnexpectedFile { relative_path } => {
                eprintln!("unexpected_file  {relative_path}")
            }
            crate::model::VerificationIssue::SignatureInvalid => {
                eprintln!("signature_invalid")
            }
            crate::model::VerificationIssue::ManifestDigestMismatch { expected, actual } => {
                eprintln!("manifest_digest_mismatch  expected={expected}  actual={actual}")
            }
            crate::model::VerificationIssue::PublicKeyMismatch {
                expected_fingerprint,
                actual_fingerprint,
            } => eprintln!(
                "public_key_mismatch  trusted={expected_fingerprint}  attestation={actual_fingerprint}"
            ),
            crate::model::VerificationIssue::UnsafePath { relative_path } => {
                eprintln!("unsafe_path  {relative_path}")
            }
            crate::model::VerificationIssue::InvalidAttestation { detail } => {
                eprintln!("invalid_attestation  {detail}")
            }
        }
    }
    if !report.valid {
        return Err(user_err("release attestation verification failed"));
    }
    Ok(())
}

fn hypothesis_command(cli: &Cli, command: &HypothesisCommand) -> Result<()> {
    match command {
        HypothesisCommand::Add {
            investigation,
            title,
            statement,
            marking,
        } => hypothesis_add_command(cli, investigation, title, statement, marking.as_deref()),
        HypothesisCommand::List { investigation } => hypothesis_list_command(cli, investigation),
        HypothesisCommand::Status {
            investigation,
            hypothesis,
            status,
        } => hypothesis_status_command(cli, investigation, hypothesis, status),
        HypothesisCommand::Link {
            investigation,
            hypothesis,
            evidence,
            stance,
            kind,
            weight,
            rationale,
        } => hypothesis_link_command(
            cli,
            HypothesisLinkArgs {
                investigation,
                hypothesis,
                evidence,
                stance,
                kind: kind.as_deref(),
                weight,
                rationale,
            },
        ),
        HypothesisCommand::Matrix { investigation } => {
            hypothesis_matrix_command(cli, investigation)
        }
    }
}

struct HypothesisLinkArgs<'a> {
    investigation: &'a str,
    hypothesis: &'a str,
    evidence: &'a str,
    stance: &'a str,
    kind: Option<&'a str>,
    weight: &'a str,
    rationale: &'a str,
}

fn hypothesis_add_command(
    cli: &Cli,
    query: &str,
    title: &str,
    statement: &str,
    marking: Option<&str>,
) -> Result<()> {
    let mut runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let marking = match marking {
        Some(raw) => Marking::parse(raw).map_err(user_err)?,
        None => Marking::Unmarked,
    };
    let hypothesis = runtime.store.add_hypothesis(
        investigation.id,
        title,
        statement,
        marking,
        Provenance::Analyst,
    )?;
    if cli.json {
        return print_json(&hypothesis);
    }
    println!(
        "Created {} {} ({})",
        hypothesis.short_ref(),
        hypothesis.title,
        hypothesis.status.as_str()
    );
    Ok(())
}

fn hypothesis_list_command(cli: &Cli, query: &str) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let hypotheses = runtime.store.list_hypotheses(investigation.id)?;
    if cli.json {
        return print_json(&hypotheses);
    }
    if hypotheses.is_empty() {
        println!("No hypotheses.");
        return Ok(());
    }
    for hypothesis in hypotheses {
        println!(
            "{}  {:<10}  {}  {}",
            hypothesis.short_ref(),
            hypothesis.status.as_str(),
            hypothesis.provenance.badge(),
            hypothesis.title
        );
    }
    Ok(())
}

fn hypothesis_status_command(
    cli: &Cli,
    query: &str,
    hypothesis_ref: &str,
    status: &str,
) -> Result<()> {
    let mut runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let data = runtime.store.load_investigation(investigation.id)?;
    let workspace = Workspace::new(data);
    let hypothesis_id = resolve_hypothesis_id(&workspace, hypothesis_ref)?;
    let status = HypothesisStatus::require(status).map_err(user_err)?;
    let updated = runtime
        .store
        .set_hypothesis_status(investigation.id, hypothesis_id, status)?;
    if cli.json {
        return print_json(&updated);
    }
    println!(
        "{} status set to {}",
        updated.short_ref(),
        updated.status.as_str()
    );
    Ok(())
}

fn hypothesis_link_command(cli: &Cli, args: HypothesisLinkArgs<'_>) -> Result<()> {
    let mut runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(args.investigation)?;
    let data = runtime.store.load_investigation(investigation.id)?;
    let workspace = Workspace::new(data);
    let hypothesis_id = resolve_hypothesis_id(&workspace, args.hypothesis)?;
    let (evidence_kind, evidence_id) =
        resolve_evidence_target(&workspace, args.evidence, args.kind)?;
    let stance = EvidenceStance::require(args.stance).map_err(user_err)?;
    let weight = EvidenceWeight::require(args.weight).map_err(user_err)?;
    let link = runtime.store.link_hypothesis_evidence(
        investigation.id,
        crate::storage::LinkHypothesisEvidence {
            hypothesis_id,
            evidence_kind,
            evidence_id,
            stance,
            weight,
            rationale: args.rationale.to_string(),
            provenance: Provenance::Analyst,
        },
    )?;
    if cli.json {
        return print_json(&link);
    }
    println!(
        "Linked {} {} to hypothesis ({})",
        evidence_kind.as_str(),
        evidence_id,
        stance.as_str()
    );
    Ok(())
}

fn hypothesis_matrix_command(cli: &Cli, query: &str) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let data = runtime.store.load_investigation(investigation.id)?;
    let matrix = ach_matrix(&data.hypotheses, &data.hypothesis_evidence);
    if cli.json {
        return print_json(&matrix);
    }
    if matrix.hypotheses.is_empty() {
        println!("No hypotheses.");
        return Ok(());
    }
    println!("ACH MATRIX (fewest inconsistencies first)");
    for row in &matrix.hypotheses {
        let reference = data
            .hypotheses
            .iter()
            .find(|hypothesis| hypothesis.id == row.hypothesis_id)
            .map(|hypothesis| hypothesis.short_ref().to_string())
            .unwrap_or_else(|| row.hypothesis_id.to_string());
        println!(
            "{:>2}. {}  inconsist={}  support={}  +/-/0={}/{}/{}  {}",
            row.rank,
            reference,
            row.inconsistency_score,
            row.support_score,
            row.supports_count,
            row.refutes_count,
            row.neutral_count,
            row.title
        );
    }
    let diagnostic: Vec<_> = matrix
        .evidence
        .iter()
        .filter(|row| row.diagnostic)
        .collect();
    println!();
    if diagnostic.is_empty() {
        println!("Diagnostic evidence: (none)");
    } else {
        println!("Diagnostic evidence:");
        for row in diagnostic {
            println!(
                "  {} {}  score={}",
                row.evidence_kind.as_str(),
                row.evidence_id,
                row.diagnosticity_score
            );
        }
    }
    Ok(())
}

fn source_command(cli: &Cli, command: &SourceCommand) -> Result<()> {
    match command {
        SourceCommand::Grade {
            investigation,
            source,
            rating,
            clear,
        } => grade_source_command(cli, investigation, source, rating.as_deref(), *clear),
    }
}

fn finding_command(cli: &Cli, command: &FindingCommand) -> Result<()> {
    match command {
        FindingCommand::Grade {
            investigation,
            finding,
            rating,
            clear,
        } => grade_finding_command(cli, investigation, finding, rating.as_deref(), *clear),
    }
}

fn assertion_command(cli: &Cli, command: &AssertionCommand) -> Result<()> {
    match command {
        AssertionCommand::Grade {
            investigation,
            assertion,
            rating,
            clear,
        } => grade_assertion_command(cli, investigation, assertion, rating.as_deref(), *clear),
    }
}

fn parse_grade_argument(rating: Option<&str>, clear: bool) -> Result<Option<AdmiraltyRating>> {
    if clear {
        return Ok(None);
    }
    let raw = rating.ok_or_else(|| user_err("pass an Admiralty rating A1..F6 or --clear"))?;
    AdmiraltyRating::parse(raw).map(Some).map_err(user_err)
}

fn parse_optional_admiralty(raw: Option<&str>) -> Result<Option<AdmiraltyRating>> {
    match raw {
        None => Ok(None),
        Some(value) => AdmiraltyRating::parse(value).map(Some).map_err(user_err),
    }
}

fn resolve_kind_ref(workspace: &Workspace, reference: &str, kind: RefKind) -> Result<Uuid> {
    if let Ok(parsed) = reference.parse::<crate::model::ShortRef>()
        && parsed.kind == kind
        && let Some(id) = workspace.resolve_ref(parsed)
    {
        return Ok(id);
    }
    if let Ok(id) = Uuid::parse_str(reference) {
        let present = match kind {
            RefKind::Source => workspace.data.sources.iter().any(|item| item.id == id),
            RefKind::Finding => workspace.data.findings.iter().any(|item| item.id == id),
            _ => false,
        };
        if present {
            return Ok(id);
        }
    }
    Err(user_err(format!(
        "unknown {} {reference:?}; use {}-n or a UUID",
        kind.noun().to_ascii_lowercase(),
        kind.prefix()
    )))
}

fn grade_source_command(
    cli: &Cli,
    investigation_query: &str,
    source_query: &str,
    rating: Option<&str>,
    clear: bool,
) -> Result<()> {
    let mut runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(investigation_query)?;
    let data = runtime.store.load_investigation(investigation.id)?;
    let workspace = Workspace::new(data);
    let source_id = resolve_kind_ref(&workspace, source_query, RefKind::Source)?;
    let admiralty = parse_grade_argument(rating, clear)?;
    let source = runtime
        .store
        .set_source_admiralty(source_id, admiralty)
        .map_err(user_err)?;
    if cli.json {
        return print_json(&source);
    }
    match source.admiralty {
        Some(grade) => println!(
            "graded {} [{}] {}",
            source.short_ref(),
            grade.as_str(),
            source.title
        ),
        None => println!("cleared Admiralty grade on {}", source.short_ref()),
    }
    Ok(())
}

fn grade_finding_command(
    cli: &Cli,
    investigation_query: &str,
    finding_query: &str,
    rating: Option<&str>,
    clear: bool,
) -> Result<()> {
    let mut runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(investigation_query)?;
    let data = runtime.store.load_investigation(investigation.id)?;
    let workspace = Workspace::new(data);
    let finding_id = resolve_kind_ref(&workspace, finding_query, RefKind::Finding)?;
    let admiralty = parse_grade_argument(rating, clear)?;
    let finding = runtime
        .store
        .set_finding_admiralty(finding_id, admiralty)
        .map_err(user_err)?;
    if cli.json {
        return print_json(&finding);
    }
    match finding.admiralty {
        Some(grade) => println!(
            "graded {} [{}] {}",
            finding.short_ref(),
            grade.as_str(),
            finding.title
        ),
        None => println!("cleared Admiralty grade on {}", finding.short_ref()),
    }
    Ok(())
}

fn grade_assertion_command(
    cli: &Cli,
    investigation_query: &str,
    assertion_query: &str,
    rating: Option<&str>,
    clear: bool,
) -> Result<()> {
    let mut runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(investigation_query)?;
    let assertion_id = Uuid::parse_str(assertion_query).map_err(|_| {
        user_err(format!(
            "assertion id must be a UUID; got {assertion_query:?}"
        ))
    })?;
    let exists = runtime
        .store
        .load_investigation(investigation.id)?
        .property_assertions
        .iter()
        .any(|item| item.id == assertion_id);
    if !exists {
        return Err(user_err(format!(
            "unknown assertion {assertion_query} in this investigation"
        )));
    }
    let admiralty = parse_grade_argument(rating, clear)?;
    let assertion = runtime
        .store
        .set_assertion_admiralty(assertion_id, admiralty)
        .map_err(user_err)?;
    if cli.json {
        return print_json(&assertion);
    }
    match assertion.admiralty {
        Some(grade) => println!(
            "graded assertion {} [{}] {}={}",
            assertion.id,
            grade.as_str(),
            assertion.key,
            assertion.value
        ),
        None => println!("cleared Admiralty grade on assertion {}", assertion.id),
    }
    Ok(())
}

fn corroboration_command(
    cli: &Cli,
    investigation_query: &str,
    max_marking: Option<&str>,
    as_of: Option<&str>,
    known_at: Option<&str>,
) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(investigation_query)?;
    let known_at_ts = parse_optional_rfc3339(known_at, "--known-at")?;
    let workspace = load_workspace_as_of(&runtime.store, investigation.id, as_of, known_at)?;
    let data = match max_marking {
        Some(raw) => {
            let ceiling = Marking::parse(raw).map_err(user_err)?;
            redact_investigation(&workspace.data, ceiling).0
        }
        None => workspace.data,
    };
    let report = analyze_corroboration_as_of(&data, known_at_ts);
    if cli.json {
        return print_json(&report);
    }
    println!(
        "Corroboration: {} corroborated, {} single-origin echo, {} uncorroborated, {} warning(s)",
        report.corroborated,
        report.single_origin_echo,
        report.uncorroborated,
        report.circular_warning_count
    );
    for claim in &report.claims {
        println!(
            "- {} {}  origins={} sources={} status={}",
            claim.kind.as_str(),
            claim.claim_key,
            claim.distinct_origins,
            claim.distinct_sources,
            claim.status.as_str()
        );
        for warning in &claim.circular_warnings {
            println!("    ! {warning}");
        }
    }
    Ok(())
}

fn require_case(store: &Store, case: Option<&str>) -> Result<crate::model::Investigation> {
    match case {
        Some(query) => store.require_investigation(query),
        None => {
            let listed = store.list_investigations()?;
            match listed.as_slice() {
                [only] => Ok(only.investigation.clone()),
                [] => Err(user_err(
                    "no investigation exists; pass --case <name-or-id>",
                )),
                _ => Err(user_err(
                    "multiple investigations exist; pass --case <name-or-id>",
                )),
            }
        }
    }
}

fn oql_command(
    cli: &Cli,
    query: &str,
    case: Option<&str>,
    as_of: Option<&str>,
    known_at: Option<&str>,
    max_marking: Option<&str>,
) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = require_case(&runtime.store, case)?;
    let known_at_ts = parse_optional_rfc3339(known_at, "--known-at")?;
    let as_of_ts = as_of
        .map(|value| parse_rfc3339_arg(value, "--as-of"))
        .transpose()?;
    if known_at_ts.is_some() && as_of_ts.is_none() {
        return Err(user_err(
            "--known-at requires --as-of (transaction time is only meaningful with a valid-time)",
        ));
    }
    let workspace = Workspace::new(runtime.store.load_investigation(investigation.id)?);
    let ceiling = parse_max_marking(max_marking)?;
    let matches = crate::query::run_oql_view(&workspace, query, as_of_ts, known_at_ts, ceiling)
        .map_err(user_err)?;
    if cli.json {
        return print_json(&matches);
    }
    println!("OQL  {} match(es)", matches.len());
    for item in &matches {
        let reference = workspace
            .ref_of(item.entity_id)
            .map(|value| value.to_string())
            .unwrap_or_else(|| item.entity_id.to_string());
        let label = if item.label.trim().is_empty() {
            item.value.as_str()
        } else {
            item.label.as_str()
        };
        println!(
            "  {reference}  {}  {label}  degree={}",
            item.kind, item.degree
        );
    }
    Ok(())
}

fn view_command(cli: &Cli, command: &ViewCommand) -> Result<()> {
    match command {
        ViewCommand::Save {
            name,
            query,
            description,
            max_marking,
            case,
        } => view_save_command(
            cli,
            name,
            query,
            description,
            max_marking.as_deref(),
            case.as_deref(),
        ),
        ViewCommand::List { case } => view_list_command(cli, case.as_deref()),
        ViewCommand::Run {
            name,
            case,
            as_of,
            known_at,
            max_marking,
        } => view_run_command(
            cli,
            name,
            case.as_deref(),
            as_of.as_deref(),
            known_at.as_deref(),
            max_marking.as_deref(),
        ),
        ViewCommand::Delete { name, case } => view_delete_command(cli, name, case.as_deref()),
    }
}

fn pivot_command(cli: &Cli, command: &PivotCommand) -> Result<()> {
    match command {
        PivotCommand::Lookup {
            value,
            kind,
            max_marking,
        } => pivot_lookup_command(cli, value, kind.as_deref(), max_marking.as_deref()),
        PivotCommand::Overlaps {
            case,
            kind,
            min_cases,
            limit,
            max_marking,
        } => pivot_overlaps_command(
            cli,
            case.as_deref(),
            kind.as_deref(),
            *min_cases,
            *limit,
            max_marking.as_deref(),
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn diff_command(
    cli: &Cli,
    investigation_query: &str,
    from: Option<&str>,
    to: Option<&str>,
    base_source: Option<&str>,
    head_source: Option<&str>,
    collector: Option<&str>,
    latest: bool,
    max_marking: Option<&str>,
    markdown: bool,
) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(investigation_query)?;
    let data = runtime.store.load_investigation(investigation.id)?;
    let workspace = Workspace::new(data.clone());
    let ceiling = parse_max_marking(max_marking)?;
    let from_query = match from {
        Some(raw) => Some(TemporalQuery::new(parse_rfc3339_arg(raw, "--from")?, None)),
        None => None,
    };
    let to_query = match to {
        Some(raw) => Some(TemporalQuery::new(parse_rfc3339_arg(raw, "--to")?, None)),
        None => None,
    };
    let base_source_id = match base_source {
        Some(raw) => Some(resolve_kind_ref(&workspace, raw, RefKind::Source)?),
        None => None,
    };
    let head_source_id = match head_source {
        Some(raw) => Some(resolve_kind_ref(&workspace, raw, RefKind::Source)?),
        None => None,
    };
    let options = crate::model::SnapshotDeltaOptions {
        from: from_query,
        to: to_query,
        base_source: base_source_id,
        head_source: head_source_id,
        collector: collector.map(|value| value.to_string()),
        latest,
        max_marking: ceiling,
    };
    let delta = crate::query::snapshot_delta_view(&data, options).map_err(user_err)?;
    if cli.json {
        return print_json(&delta);
    }
    if markdown {
        print!("{}", crate::model::render_snapshot_delta_markdown(&delta));
        return Ok(());
    }
    println!(
        "DIFF  mode={:?}  +entities={}  -entities={}  ~entities={}  +rels={}  -rels={}  +assertions={}  -assertions={}  ~assertions={}",
        delta.mode,
        delta.counts.appeared_entities,
        delta.counts.disappeared_entities,
        delta.counts.changed_entities,
        delta.counts.appeared_relationships,
        delta.counts.disappeared_relationships,
        delta.counts.added_assertions,
        delta.counts.removed_assertions,
        delta.counts.changed_assertions
    );
    for entity in &delta.appeared_entities {
        println!(
            "  + entity {} {} {}",
            entity.kind.as_str(),
            entity.normalized_value,
            entity.id
        );
    }
    for entity in &delta.disappeared_entities {
        println!(
            "  - entity {} {} {}",
            entity.kind.as_str(),
            entity.normalized_value,
            entity.id
        );
    }
    for entity in &delta.changed_entities {
        println!(
            "  ~ entity {} {} keys={}",
            entity.kind.as_str(),
            entity.normalized_value,
            entity.changed_keys.join(",")
        );
    }
    for relationship in &delta.appeared_relationships {
        println!(
            "  + relationship {} {} → {}",
            relationship.kind, relationship.from_id, relationship.to_id
        );
    }
    for relationship in &delta.disappeared_relationships {
        println!(
            "  - relationship {} {} → {}",
            relationship.kind, relationship.from_id, relationship.to_id
        );
    }
    for assertion in &delta.added_assertions {
        println!(
            "  + assertion {}={} on {}",
            assertion.key, assertion.value, assertion.entity_id
        );
    }
    for assertion in &delta.removed_assertions {
        println!(
            "  - assertion {}={} on {}",
            assertion.key, assertion.value, assertion.entity_id
        );
    }
    for change in &delta.changed_assertions {
        println!(
            "  ~ assertion {} on {}  {:?} → {:?}",
            change.key, change.entity_id, change.base_values, change.head_values
        );
    }
    Ok(())
}

fn pivot_lookup_command(
    cli: &Cli,
    value: &str,
    kind: Option<&str>,
    max_marking: Option<&str>,
) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let ceiling = parse_max_marking(max_marking)?;
    let report =
        crate::query::pivot_lookup_view(&runtime.store, value, kind, ceiling).map_err(user_err)?;
    if cli.json {
        return print_json(&report);
    }
    println!(
        "Pivot lookup  {:?}  kind={}  cases={}",
        report.value,
        report
            .kind
            .as_ref()
            .map(|kind| kind.as_str())
            .unwrap_or("*"),
        report.case_count
    );
    if report.occurrences.is_empty() {
        println!("No visible occurrences.");
        return Ok(());
    }
    println!(
        "{:<36} {:<20} {:<8} VALUE",
        "INVESTIGATION_ID", "NAME", "ENTITY"
    );
    for occurrence in &report.occurrences {
        println!(
            "{:<36} {:<20} E-{:<6} {}",
            occurrence.investigation_id,
            truncate_display(&occurrence.investigation_name, 20),
            occurrence.entity_seq,
            occurrence.entity_value
        );
    }
    Ok(())
}

fn pivot_overlaps_command(
    cli: &Cli,
    case: Option<&str>,
    kind: Option<&str>,
    min_cases: Option<usize>,
    limit: Option<usize>,
    max_marking: Option<&str>,
) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let ceiling = parse_max_marking(max_marking)?;
    let case_id = match case {
        Some(query) => Some(runtime.store.require_investigation(query)?.id),
        None => None,
    };
    let report =
        crate::query::pivot_overlaps_view(&runtime.store, case_id, kind, min_cases, limit, ceiling)
            .map_err(user_err)?;
    if cli.json {
        return print_json(&report);
    }
    println!(
        "Pivot overlaps  min_cases={}  shared_keys={}  shown={}",
        report.min_cases,
        report.shared_keys,
        report.clusters.len()
    );
    if report.clusters.is_empty() {
        println!("No overlapping keys.");
        return Ok(());
    }
    for cluster in &report.clusters {
        println!(
            "\n{} {}  cases={}",
            cluster.kind.as_str(),
            cluster.normalized_value,
            cluster.case_count
        );
        for occurrence in &cluster.occurrences {
            println!(
                "  {}  {}  E-{}  {}",
                occurrence.investigation_id,
                occurrence.investigation_name,
                occurrence.entity_seq,
                occurrence.entity_value
            );
        }
    }
    Ok(())
}

fn truncate_display(value: &str, width: usize) -> String {
    if value.chars().count() <= width {
        return value.to_string();
    }
    let mut truncated: String = value.chars().take(width.saturating_sub(1)).collect();
    truncated.push('…');
    truncated
}

fn view_save_command(
    cli: &Cli,
    name: &str,
    query: &str,
    description: &str,
    max_marking: Option<&str>,
    case: Option<&str>,
) -> Result<()> {
    let mut runtime = Runtime::load(cli)?;
    let investigation = require_case(&runtime.store, case)?;
    let ceiling = parse_max_marking(max_marking)?;
    let view = runtime
        .store
        .save_view(investigation.id, name, description, query, ceiling)
        .map_err(user_err)?;
    if cli.json {
        return print_json(&view);
    }
    println!("saved view {} ({})", view.name, view.id);
    Ok(())
}

fn view_list_command(cli: &Cli, case: Option<&str>) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = require_case(&runtime.store, case)?;
    let views = runtime.store.list_saved_views(investigation.id)?;
    if cli.json {
        return print_json(&views);
    }
    if views.is_empty() {
        println!("No saved views.");
        return Ok(());
    }
    for view in &views {
        let marking = view
            .default_max_marking
            .map(|value| value.as_str())
            .unwrap_or("-");
        println!(
            "{}\tmarking={}\t{}",
            view.name,
            marking,
            view.query.replace('\n', " ")
        );
    }
    Ok(())
}

fn view_run_command(
    cli: &Cli,
    name: &str,
    case: Option<&str>,
    as_of: Option<&str>,
    known_at: Option<&str>,
    max_marking: Option<&str>,
) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = require_case(&runtime.store, case)?;
    let view = runtime
        .store
        .get_saved_view(investigation.id, name)?
        .ok_or_else(|| user_err(format!("saved view {name:?} does not exist")))?;
    let known_at_ts = parse_optional_rfc3339(known_at, "--known-at")?;
    let as_of_ts = as_of
        .map(|value| parse_rfc3339_arg(value, "--as-of"))
        .transpose()?;
    if known_at_ts.is_some() && as_of_ts.is_none() {
        return Err(user_err(
            "--known-at requires --as-of (transaction time is only meaningful with a valid-time)",
        ));
    }
    let workspace = Workspace::new(runtime.store.load_investigation(investigation.id)?);
    let caller = parse_max_marking(max_marking)?;
    let ceiling = crate::query::effective_view_marking(view.default_max_marking, caller);
    let matches =
        crate::query::run_oql_view(&workspace, &view.query, as_of_ts, known_at_ts, ceiling)
            .map_err(user_err)?;
    if cli.json {
        return print_json(&serde_json::json!({
            "view": view,
            "matches": matches,
        }));
    }
    println!("VIEW  {}  {} match(es)", view.name, matches.len());
    for item in &matches {
        let reference = workspace
            .ref_of(item.entity_id)
            .map(|value| value.to_string())
            .unwrap_or_else(|| item.entity_id.to_string());
        let label = if item.label.trim().is_empty() {
            item.value.as_str()
        } else {
            item.label.as_str()
        };
        println!(
            "  {reference}  {}  {label}  degree={}",
            item.kind, item.degree
        );
    }
    Ok(())
}

fn view_delete_command(cli: &Cli, name: &str, case: Option<&str>) -> Result<()> {
    let mut runtime = Runtime::load(cli)?;
    let investigation = require_case(&runtime.store, case)?;
    let view = runtime
        .store
        .delete_saved_view(investigation.id, name)
        .map_err(user_err)?;
    if cli.json {
        return print_json(&view);
    }
    println!("deleted view {}", view.name);
    Ok(())
}

fn schema_command(cli: &Cli, command: &SchemaCommand) -> Result<()> {
    match command {
        SchemaCommand::Show { investigation } => schema_show_command(cli, investigation),
        SchemaCommand::Set {
            investigation,
            file,
        } => schema_set_command(cli, investigation, file),
        SchemaCommand::Clear { investigation } => schema_clear_command(cli, investigation),
        SchemaCommand::Validate {
            investigation,
            schema,
            max_marking,
            as_of,
            known_at,
            strict_exit,
        } => schema_validate_command(
            cli,
            investigation,
            schema.as_ref(),
            max_marking.as_deref(),
            as_of.as_deref(),
            known_at.as_deref(),
            *strict_exit,
        ),
    }
}

fn read_schema_json(path: &std::path::Path) -> Result<crate::model::OntologySchema> {
    let raw = if path.as_os_str() == "-" {
        use std::io::Read;
        let mut buffer = String::new();
        std::io::stdin()
            .read_to_string(&mut buffer)
            .wrap_err("failed to read schema JSON from stdin")?;
        buffer
    } else {
        std::fs::read_to_string(path)
            .wrap_err_with(|| format!("failed to read schema file {}", path.display()))?
    };
    let parsed: crate::model::OntologySchema = serde_json::from_str(&raw)
        .map_err(|error| user_err(format!("invalid schema JSON: {error}")))?;
    crate::model::validate_schema_definition(&parsed).map_err(user_err)
}

fn schema_show_command(cli: &Cli, investigation: &str) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(investigation)?;
    let schema = runtime.store.get_ontology_schema(investigation.id)?;
    if cli.json {
        return print_json(&serde_json::json!({ "schema": schema }));
    }
    match schema {
        None => println!(
            "Investigation {} has no ontology schema configured.",
            investigation.name
        ),
        Some(schema) => {
            println!(
                "Ontology schema for {}  mode={}  object_types={}  link_types={}",
                investigation.name,
                schema.mode.as_str(),
                schema.object_types.len(),
                schema.link_types.len()
            );
            for object in &schema.object_types {
                println!(
                    "  object {}  properties={}",
                    object.name,
                    object.properties.len()
                );
            }
            for link in &schema.link_types {
                println!("  link {}", link.kind);
            }
        }
    }
    Ok(())
}

fn schema_set_command(cli: &Cli, investigation: &str, file: &std::path::Path) -> Result<()> {
    let mut runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(investigation)?;
    let schema = read_schema_json(file)?;
    let saved = runtime
        .store
        .set_ontology_schema(investigation.id, &schema)
        .map_err(user_err)?;
    if cli.json {
        return print_json(&saved);
    }
    println!(
        "Set ontology schema for {}  mode={}  object_types={}  link_types={}",
        investigation.name,
        saved.mode.as_str(),
        saved.object_types.len(),
        saved.link_types.len()
    );
    Ok(())
}

fn schema_clear_command(cli: &Cli, investigation: &str) -> Result<()> {
    let mut runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(investigation)?;
    let cleared = runtime
        .store
        .clear_ontology_schema(investigation.id)
        .map_err(user_err)?;
    if cli.json {
        return print_json(&serde_json::json!({ "cleared": cleared }));
    }
    if cleared {
        println!("Cleared ontology schema for {}.", investigation.name);
    } else {
        println!(
            "Investigation {} had no ontology schema to clear.",
            investigation.name
        );
    }
    Ok(())
}

fn schema_validate_command(
    cli: &Cli,
    investigation: &str,
    schema_path: Option<&PathBuf>,
    max_marking: Option<&str>,
    as_of: Option<&str>,
    known_at: Option<&str>,
    strict_exit: bool,
) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(investigation)?;
    let schema = match schema_path {
        Some(path) => read_schema_json(path)?,
        None => runtime
            .store
            .get_ontology_schema(investigation.id)?
            .ok_or_else(|| {
                user_err(format!(
                    "investigation {} has no ontology schema; pass --schema <path> or run `bastion schema set`",
                    investigation.name
                ))
            })?,
    };
    let known_at_ts = parse_optional_rfc3339(known_at, "--known-at")?;
    let as_of_ts = as_of
        .map(|value| parse_rfc3339_arg(value, "--as-of"))
        .transpose()?;
    if known_at_ts.is_some() && as_of_ts.is_none() {
        return Err(user_err(
            "--known-at requires --as-of (transaction time is only meaningful with a valid-time)",
        ));
    }
    let ceiling = parse_max_marking(max_marking)?;
    let data = runtime.store.load_investigation(investigation.id)?;
    let report = crate::model::validate_investigation_schema(
        &data,
        &schema,
        &crate::model::SchemaValidationOptions {
            max_marking: ceiling,
            as_of: as_of_ts,
            known_at: known_at_ts,
        },
    );
    if cli.json {
        print_json(&report)?;
    } else {
        print!("{}", report.to_markdown());
    }
    if strict_exit && !report.conformant {
        std::process::exit(1);
    }
    Ok(())
}

fn resolve_hypothesis_id(workspace: &Workspace, reference: &str) -> Result<Uuid> {
    if let Ok(parsed) = reference.parse::<crate::model::ShortRef>()
        && parsed.kind == crate::model::RefKind::Hypothesis
        && let Some(id) = workspace.resolve_ref(parsed)
    {
        return Ok(id);
    }
    if let Ok(id) = Uuid::parse_str(reference)
        && workspace
            .data
            .hypotheses
            .iter()
            .any(|hypothesis| hypothesis.id == id)
    {
        return Ok(id);
    }
    Err(user_err(format!(
        "unknown hypothesis {reference:?}; use H-n or a hypothesis UUID"
    )))
}

fn resolve_evidence_target(
    workspace: &Workspace,
    reference: &str,
    kind: Option<&str>,
) -> Result<(EvidenceKind, Uuid)> {
    if let Ok(parsed) = reference.parse::<crate::model::ShortRef>() {
        let evidence_kind = match parsed.kind {
            crate::model::RefKind::Source => EvidenceKind::Source,
            crate::model::RefKind::Finding => EvidenceKind::Finding,
            crate::model::RefKind::Entity => EvidenceKind::Entity,
            crate::model::RefKind::Event => EvidenceKind::Event,
            crate::model::RefKind::Note => EvidenceKind::Note,
            other => {
                return Err(user_err(format!(
                    "cannot link {} as ACH evidence; use S/F/E/C/N",
                    other.prefix()
                )));
            }
        };
        let id = workspace
            .resolve_ref(parsed)
            .ok_or_else(|| user_err(format!("unknown evidence reference {reference}")))?;
        return Ok((evidence_kind, id));
    }
    let id = Uuid::parse_str(reference)
        .map_err(|_| user_err(format!("unknown evidence {reference:?}")))?;
    let evidence_kind = EvidenceKind::require(kind.unwrap_or(""))
        .map_err(|_| user_err("pass --kind when evidence is a bare UUID"))?;
    Ok((evidence_kind, id))
}

fn print_json(value: &impl serde::Serialize) -> Result<()> {
    println!(
        "{}",
        serde_json::to_string_pretty(value).wrap_err("could not serialize JSON")?
    );
    Ok(())
}

fn export_interoperability(
    cli: &Cli,
    query: &str,
    output: Option<&std::path::Path>,
    format: crate::export::ExportFormat,
    max_marking: Option<crate::model::Marking>,
    as_of: Option<TemporalQuery>,
) -> Result<()> {
    let mut runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let data = runtime.store.load_investigation(investigation.id)?;
    let options = crate::export::ExportOptions { max_marking, as_of };
    let prepared = crate::export::prepare_export(&data, &options);
    let body = crate::export::render_export(&prepared, format);
    let destination = match output {
        Some(path) if path.as_os_str() == "-" => None,
        Some(path) => Some(path.to_path_buf()),
        None => Some(PathBuf::from(format!(
            "{}-{}.{}",
            crate::paths::sanitize_filename(&investigation.name),
            format.as_str(),
            format.default_extension()
        ))),
    };
    match destination {
        None => {
            print!("{body}");
        }
        Some(path) => {
            crate::files::write_atomically(&path, body.as_bytes())
                .wrap_err_with(|| format!("could not write {}", path.display()))?;
            runtime
                .store
                .record_export(investigation.id, &path.display().to_string())?;
            println!(
                "Wrote {} export ({}) to {}",
                format.as_str(),
                format.content_type(),
                path.display()
            );
        }
    }
    if let Some(manifest) = prepared.redaction {
        eprintln!(
            "Redacted {} record(s) above {}",
            manifest.total_redacted,
            manifest.max_marking.label()
        );
    }
    Ok(())
}

fn export_csv_pair(
    cli: &Cli,
    query: &str,
    output: Option<&std::path::Path>,
    max_marking: Option<crate::model::Marking>,
    as_of: Option<TemporalQuery>,
) -> Result<()> {
    let mut runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let data = runtime.store.load_investigation(investigation.id)?;
    let options = crate::export::ExportOptions { max_marking, as_of };
    let prepared = crate::export::prepare_export(&data, &options);
    let nodes = crate::export::render_csv_nodes(&prepared);
    let edges = crate::export::render_csv_edges(&prepared);
    let directory = match output {
        Some(path) => path.to_path_buf(),
        None => PathBuf::from(format!(
            "{}-csv",
            crate::paths::sanitize_filename(&investigation.name)
        )),
    };
    std::fs::create_dir_all(&directory)
        .wrap_err_with(|| format!("could not create {}", directory.display()))?;
    let nodes_path = directory.join("nodes.csv");
    let edges_path = directory.join("edges.csv");
    crate::files::write_atomically(&nodes_path, nodes.as_bytes())
        .wrap_err_with(|| format!("could not write {}", nodes_path.display()))?;
    crate::files::write_atomically(&edges_path, edges.as_bytes())
        .wrap_err_with(|| format!("could not write {}", edges_path.display()))?;
    runtime
        .store
        .record_export(investigation.id, &directory.display().to_string())?;
    println!(
        "Wrote CSV graph export (nodes + edges) to {}",
        directory.display()
    );
    if let Some(manifest) = prepared.redaction {
        eprintln!(
            "Redacted {} record(s) above {}",
            manifest.total_redacted,
            manifest.max_marking.label()
        );
    }
    Ok(())
}

fn get_object_command(cli: &Cli, query: &str, reference: &str) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let view = crate::query::object_view_for_ref(&runtime.store, investigation.id, reference)
        .map_err(user_err)?;
    print_json(&view)
}

fn objects_command(cli: &Cli, query: &str, kind: Option<&str>) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let data = runtime.store.load_investigation(investigation.id)?;
    let workspace = Workspace::new(data);
    let parsed = kind
        .map(crate::query::parse_entity_kind_filter)
        .transpose()
        .map_err(user_err)?;
    let objects = crate::query::list_objects(&workspace, parsed.as_ref());
    print_json(&objects)
}

fn entity_command(cli: &Cli, command: &EntityCommand) -> Result<()> {
    match command {
        EntityCommand::Assertions {
            investigation,
            entity,
            history,
        } => entity_assertions_command(cli, investigation, entity, *history),
        EntityCommand::Assert {
            investigation,
            entity,
            key,
            value,
            valid_from,
            valid_to,
            admiralty,
        } => entity_assert_command(
            cli,
            investigation,
            entity,
            key,
            value,
            valid_from.as_deref(),
            valid_to.as_deref(),
            admiralty.as_deref(),
        ),
        EntityCommand::Conflicts {
            investigation,
            entity,
        } => entity_conflicts_command(cli, investigation, entity),
    }
}

#[allow(clippy::too_many_arguments)]
fn entity_assert_command(
    cli: &Cli,
    investigation_query: &str,
    entity_query: &str,
    key: &str,
    value: &str,
    valid_from: Option<&str>,
    valid_to: Option<&str>,
    admiralty: Option<&str>,
) -> Result<()> {
    let mut runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(investigation_query)?;
    let data = runtime.store.load_investigation(investigation.id)?;
    let workspace = Workspace::new(data);
    let entity_id = resolve_entity_query(&workspace, entity_query)?;
    let valid_from = parse_optional_rfc3339(valid_from, "--valid-from")?;
    let valid_to = parse_optional_rfc3339(valid_to, "--valid-to")?;
    let admiralty = parse_optional_admiralty(admiralty)?;
    let input = NewPropertyAssertion::new(entity_id, key, value, Provenance::Analyst)
        .with_asserted_by(runtime.store.identity().user_id.clone())
        .with_validity(valid_from, valid_to)
        .with_admiralty(admiralty);
    let assertion = runtime
        .store
        .assert_property(investigation.id, input)
        .map_err(user_err)?;
    if cli.json {
        return print_json(&assertion);
    }
    let grade = assertion
        .admiralty
        .map(|rating| format!("  admiralty={}", rating.as_str()))
        .unwrap_or_default();
    println!(
        "asserted {}={} on {}  id={}{grade}",
        assertion.key, assertion.value, entity_query, assertion.id
    );
    Ok(())
}

fn entity_assertions_command(
    cli: &Cli,
    investigation_query: &str,
    entity_query: &str,
    include_history: bool,
) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(investigation_query)?;
    let data = runtime.store.load_investigation(investigation.id)?;
    let workspace = Workspace::new(data);
    let entity_id = resolve_entity_query(&workspace, entity_query)?;
    let assertions = runtime
        .store
        .list_property_assertions(entity_id, include_history)
        .map_err(user_err)?;
    if cli.json {
        return print_json(&assertions);
    }
    if assertions.is_empty() {
        println!("(no property assertions)");
        return Ok(());
    }
    println!(
        "{:<16} {:<24} {:<4} {:<8} {:<10} {:<24} STATE",
        "KEY", "VALUE", "PROV", "CONF", "SOURCE", "ASSERTED"
    );
    for assertion in &assertions {
        let source = assertion
            .source_id
            .and_then(|id| workspace.ref_of(id))
            .map(|reference| reference.to_string())
            .unwrap_or_else(|| "-".into());
        let state = if assertion.is_active() {
            "active".to_string()
        } else {
            match assertion.superseded_by {
                Some(id) => format!("superseded→{id}"),
                None => "superseded".into(),
            }
        };
        println!(
            "{:<16} {:<24} {:<4} {:<8} {:<10} {:<24} {}",
            truncate_cli(&assertion.key, 16),
            truncate_cli(&assertion.value, 24),
            assertion.provenance.badge(),
            assertion.confidence.as_str(),
            source,
            assertion.asserted_at.to_rfc3339(),
            state
        );
    }
    Ok(())
}

fn entity_conflicts_command(
    cli: &Cli,
    investigation_query: &str,
    entity_query: &str,
) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(investigation_query)?;
    let data = runtime.store.load_investigation(investigation.id)?;
    let workspace = Workspace::new(data);
    let entity_id = resolve_entity_query(&workspace, entity_query)?;
    let conflicts = runtime
        .store
        .entity_conflicts(entity_id)
        .map_err(user_err)?;
    if cli.json {
        return print_json(&conflicts);
    }
    print_property_conflicts_text(&workspace, &conflicts);
    Ok(())
}

fn print_property_conflicts_text(
    workspace: &Workspace,
    conflicts: &[crate::model::PropertyConflict],
) {
    if conflicts.is_empty() {
        println!("(no property conflicts)");
        return;
    }
    for conflict in conflicts {
        let values: Vec<String> = conflict
            .assertions
            .iter()
            .map(|item| item.value.clone())
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        println!(
            "CONFLICT  {}  {} distinct value(s): {}",
            conflict.key,
            values.len(),
            values.join(" | ")
        );
        for assertion in &conflict.assertions {
            let entity_ref = workspace
                .ref_of(assertion.entity_id)
                .map(|reference| reference.to_string())
                .unwrap_or_else(|| assertion.entity_id.to_string());
            let source = assertion
                .source_id
                .and_then(|id| workspace.ref_of(id))
                .map(|reference| reference.to_string())
                .unwrap_or_else(|| "-".into());
            println!(
                "  {}  {}  [{}]  {}  src={}  {}",
                entity_ref,
                truncate_cli(&assertion.value, 24),
                assertion.provenance.badge(),
                assertion.confidence.as_str(),
                source,
                assertion.asserted_at.to_rfc3339()
            );
        }
    }
}

fn truncate_cli(value: &str, width: usize) -> String {
    if value.chars().count() <= width {
        return value.to_string();
    }
    let mut truncated: String = value.chars().take(width.saturating_sub(1)).collect();
    truncated.push('…');
    truncated
}

fn search_command(
    cli: &Cli,
    investigation: &str,
    query: &str,
    kind: Option<&str>,
    limit: Option<u32>,
    cursor: Option<&str>,
) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(investigation)?;
    let page = crate::query::search_case_view(
        &runtime.store,
        investigation.id,
        query,
        kind,
        limit,
        cursor,
    )
    .map_err(user_err)?;
    if cli.json {
        return print_json(&page);
    }
    if page.hits.is_empty() {
        println!("No matches.");
        return Ok(());
    }
    for hit in &page.hits {
        println!(
            "{:<4}  {:<8}  {}{}",
            hit.short_ref,
            hit.kind,
            hit.title,
            if hit.snippet.is_empty() {
                String::new()
            } else {
                format!("  {}", hit.snippet)
            }
        );
    }
    if let Some(next) = &page.next_cursor {
        println!("next_cursor={next}");
    }
    Ok(())
}

fn graph_command(cli: &Cli, command: &GraphCommand) -> Result<()> {
    match command {
        GraphCommand::Path {
            investigation,
            from,
            to,
            directed,
            max_hops,
            max_paths,
            as_of,
            known_at,
        } => graph_path_command(
            cli,
            investigation,
            from,
            to,
            *directed,
            *max_hops,
            *max_paths,
            as_of.as_deref(),
            known_at.as_deref(),
        ),
        GraphCommand::Common {
            investigation,
            left,
            right,
            as_of,
            known_at,
        } => graph_common_command(
            cli,
            investigation,
            left,
            right,
            as_of.as_deref(),
            known_at.as_deref(),
        ),
        GraphCommand::Predict {
            investigation,
            entity,
            min_common,
            limit,
            as_of,
            known_at,
        } => graph_predict_command(
            cli,
            investigation,
            entity.as_deref(),
            *min_common,
            *limit,
            as_of.as_deref(),
            known_at.as_deref(),
        ),
        GraphCommand::Components {
            investigation,
            min_size,
            as_of,
            known_at,
        } => graph_components_command(
            cli,
            investigation,
            *min_size,
            as_of.as_deref(),
            known_at.as_deref(),
        ),
        GraphCommand::Bridges {
            investigation,
            as_of,
            known_at,
        } => graph_bridges_command(cli, investigation, as_of.as_deref(), known_at.as_deref()),
        GraphCommand::Centrality {
            investigation,
            top,
            directed,
            as_of,
            known_at,
            max_marking,
        } => graph_centrality_command(
            cli,
            investigation,
            *top,
            *directed,
            as_of.as_deref(),
            known_at.as_deref(),
            max_marking.as_deref(),
        ),
        GraphCommand::Communities {
            investigation,
            min_size,
            as_of,
            known_at,
            max_marking,
        } => graph_communities_command(
            cli,
            investigation,
            *min_size,
            as_of.as_deref(),
            known_at.as_deref(),
            max_marking.as_deref(),
        ),
        GraphCommand::PatternOfLife {
            investigation,
            entity,
            tz_offset,
            bucket_secs,
            z_threshold,
            as_of,
            known_at,
            max_marking,
        } => graph_pattern_of_life_command(
            cli,
            investigation,
            entity.as_deref(),
            *tz_offset,
            *bucket_secs,
            *z_threshold,
            as_of.as_deref(),
            known_at.as_deref(),
            max_marking.as_deref(),
        ),
        GraphCommand::CoOccurrence {
            investigation,
            window_secs,
            min_count,
            limit,
            as_of,
            known_at,
            max_marking,
        } => graph_co_occurrence_command(
            cli,
            investigation,
            *window_secs,
            *min_count,
            *limit,
            as_of.as_deref(),
            known_at.as_deref(),
            max_marking.as_deref(),
        ),
        GraphCommand::Diff {
            investigation,
            from,
            to,
            known_at,
        } => graph_diff_command(cli, investigation, from, to, known_at.as_deref()),
        GraphCommand::Motifs {
            investigation,
            min_star_degree,
            min_shared_pivots,
            limit,
            max_marking,
            as_of,
            known_at,
        } => graph_motifs_command(
            cli,
            investigation,
            *min_star_degree,
            *min_shared_pivots,
            *limit,
            max_marking.as_deref(),
            as_of.as_deref(),
            known_at.as_deref(),
        ),
        GraphCommand::Cycles {
            investigation,
            directed,
            undirected,
            max_len,
            limit,
            max_marking,
            as_of,
            known_at,
        } => graph_cycles_command(
            cli,
            investigation,
            !*undirected || *directed,
            *max_len,
            *limit,
            max_marking.as_deref(),
            as_of.as_deref(),
            known_at.as_deref(),
        ),
        GraphCommand::EgoDiff {
            investigation,
            entity,
            from,
            to,
            depth,
            as_of_axis,
            known_at,
            max_marking,
        } => graph_ego_diff_command(
            cli,
            investigation,
            entity,
            from,
            to,
            *depth,
            as_of_axis.as_deref(),
            known_at.as_deref(),
            max_marking.as_deref(),
        ),
        GraphCommand::Link {
            investigation,
            from,
            kind,
            to,
            valid_from,
            valid_to,
        } => graph_link_command(
            cli,
            investigation,
            from,
            kind,
            to,
            valid_from.as_deref(),
            valid_to.as_deref(),
        ),
        GraphCommand::SetValidity {
            investigation,
            relationship,
            valid_from,
            valid_to,
        } => graph_set_validity_command(
            cli,
            investigation,
            relationship,
            valid_from.as_deref(),
            valid_to.as_deref(),
        ),
    }
}

fn parse_rfc3339_arg(raw: &str, flag: &str) -> Result<Timestamp> {
    DateTime::parse_from_rfc3339(raw.trim())
        .map(|parsed| parsed.with_timezone(&Utc).trunc_subsecs(3))
        .map_err(|_| user_err(format!("invalid RFC3339 timestamp for {flag}: {raw:?}")))
}

fn parse_optional_rfc3339(raw: Option<&str>, flag: &str) -> Result<Option<Timestamp>> {
    raw.map(|value| parse_rfc3339_arg(value, flag)).transpose()
}

fn load_workspace_as_of(
    store: &Store,
    investigation_id: Uuid,
    as_of: Option<&str>,
    known_at: Option<&str>,
) -> Result<Workspace> {
    load_workspace_as_of_redacted(store, investigation_id, as_of, known_at, None)
}

fn load_workspace_as_of_redacted(
    store: &Store,
    investigation_id: Uuid,
    as_of: Option<&str>,
    known_at: Option<&str>,
    max_marking: Option<&str>,
) -> Result<Workspace> {
    let data = store.load_investigation(investigation_id)?;
    let data = match as_of {
        None => {
            if known_at.is_some() {
                return Err(user_err(
                    "--known-at requires --as-of (transaction time is only meaningful with a valid-time)",
                ));
            }
            data
        }
        Some(as_of) => {
            let valid_at = parse_rfc3339_arg(as_of, "--as-of")?;
            let known_at = parse_optional_rfc3339(known_at, "--known-at")?;
            snapshot_as_of(&data, TemporalQuery::new(valid_at, known_at))
        }
    };
    let ceiling = parse_max_marking(max_marking)?;
    let data = match ceiling {
        Some(marking) => crate::model::redact_investigation(&data, marking).0,
        None => data,
    };
    Ok(Workspace::new(data))
}

#[allow(clippy::too_many_arguments)]
fn graph_path_command(
    cli: &Cli,
    query: &str,
    from: &str,
    to: &str,
    directed: bool,
    max_hops: Option<usize>,
    max_paths: Option<usize>,
    as_of: Option<&str>,
    known_at: Option<&str>,
) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let workspace = load_workspace_as_of(&runtime.store, investigation.id, as_of, known_at)?;
    let report =
        crate::query::shortest_paths_view(&workspace, from, to, directed, max_hops, max_paths)
            .map_err(user_err)?;
    if cli.json {
        return print_json(&report);
    }
    println!(
        "PATH  {} → {}  {}  max_hops={}  {} path(s)",
        from,
        to,
        report.direction.as_str(),
        report.max_hops,
        report.paths.len()
    );
    if report.paths.is_empty() {
        println!("  No path.");
        return Ok(());
    }
    for (index, path) in report.paths.iter().enumerate() {
        let labels: Vec<String> = path
            .entity_ids
            .iter()
            .map(|id| {
                workspace
                    .ref_of(*id)
                    .map(|reference| reference.to_string())
                    .unwrap_or_else(|| id.to_string())
            })
            .collect();
        println!(
            "  [{}] {} hop(s): {}",
            index + 1,
            path.hops,
            labels.join(" → ")
        );
        for step in &path.steps {
            let mark = if step.reversed { "←" } else { "→" };
            println!(
                "      {} {} {} ({})",
                mark,
                step.relationship_kind,
                step.relationship_id,
                step.provenance.as_str()
            );
        }
    }
    Ok(())
}

fn graph_common_command(
    cli: &Cli,
    query: &str,
    left: &str,
    right: &str,
    as_of: Option<&str>,
    known_at: Option<&str>,
) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let workspace = load_workspace_as_of(&runtime.store, investigation.id, as_of, known_at)?;
    let report = crate::query::common_neighbors_view(&workspace, left, right).map_err(user_err)?;
    if cli.json {
        return print_json(&report);
    }
    println!(
        "COMMON  {} ∩ {}  jaccard={:.4}  adamic_adar={:.4}  {} neighbor(s)",
        left,
        right,
        report.jaccard_similarity,
        report.adamic_adar,
        report.neighbors.len()
    );
    for neighbor in &report.neighbors {
        let reference = workspace
            .ref_of(neighbor.entity_id)
            .map(|value| value.to_string())
            .unwrap_or_default();
        println!(
            "  {:<6} {:<10} {:<24} degree={}",
            reference, neighbor.kind, neighbor.value, neighbor.degree
        );
    }
    Ok(())
}

fn graph_predict_command(
    cli: &Cli,
    query: &str,
    entity: Option<&str>,
    min_common: Option<usize>,
    limit: Option<usize>,
    as_of: Option<&str>,
    known_at: Option<&str>,
) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let workspace = load_workspace_as_of(&runtime.store, investigation.id, as_of, known_at)?;
    let options = crate::model::LinkPredictOptions {
        entity_id: None,
        min_common_neighbors: min_common.unwrap_or(crate::model::DEFAULT_MIN_COMMON_NEIGHBORS),
        limit: limit.unwrap_or(crate::model::DEFAULT_PREDICT_LIMIT),
        rank_by: crate::model::LinkPredictRankBy::AdamicAdar,
    };
    let report = crate::query::link_predict_view(&workspace, options, entity).map_err(user_err)?;
    if cli.json {
        return print_json(&report);
    }
    println!(
        "PREDICT  candidates={}  listed={}  min_common={}  limit={}  ANL analytical leads (never auto-link)",
        report.candidate_count,
        report.predictions.len(),
        report.min_common_neighbors,
        report.limit
    );
    for lead in &report.predictions {
        let from_ref = workspace
            .ref_of(lead.from_id)
            .map(|reference| reference.to_string())
            .unwrap_or_else(|| lead.from_id.to_string());
        let to_ref = workspace
            .ref_of(lead.to_id)
            .map(|reference| reference.to_string())
            .unwrap_or_else(|| lead.to_id.to_string());
        println!(
            "  {} ({}) ↔ {} ({})  aa={:.4}  jaccard={:.4}  common={}  {}",
            from_ref,
            lead.from_label,
            to_ref,
            lead.to_label,
            lead.adamic_adar,
            lead.jaccard,
            lead.common_neighbors,
            lead.rationale
        );
    }
    Ok(())
}

fn graph_components_command(
    cli: &Cli,
    query: &str,
    min_size: Option<usize>,
    as_of: Option<&str>,
    known_at: Option<&str>,
) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let workspace = load_workspace_as_of(&runtime.store, investigation.id, as_of, known_at)?;
    let report = crate::query::components_view(&workspace, min_size);
    if cli.json {
        return print_json(&report);
    }
    println!(
        "COMPONENTS  total={}  isolated={}  listed={}",
        report.total_components,
        report.isolated_count,
        report.components.len()
    );
    for component in &report.components {
        let hubs: Vec<String> = component
            .top_hubs
            .iter()
            .map(|hub| {
                format!(
                    "{}({})",
                    workspace
                        .ref_of(hub.entity_id)
                        .map(|reference| reference.to_string())
                        .unwrap_or_else(|| hub.value.clone()),
                    hub.degree
                )
            })
            .collect();
        println!(
            "  #{} size={} edges={} density={:.3} hubs={}",
            component.index,
            component.size,
            component.edge_count,
            component.density,
            hubs.join(",")
        );
    }
    Ok(())
}

fn graph_bridges_command(
    cli: &Cli,
    query: &str,
    as_of: Option<&str>,
    known_at: Option<&str>,
) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let workspace = load_workspace_as_of(&runtime.store, investigation.id, as_of, known_at)?;
    let report = crate::query::bridges_view(&workspace);
    if cli.json {
        return print_json(&report);
    }
    println!(
        "BRIDGES  {} bridge(s)  {} articulation point(s)",
        report.bridges.len(),
        report.articulation_points.len()
    );
    for bridge in &report.bridges {
        let from = workspace
            .ref_of(bridge.from_id)
            .map(|reference| reference.to_string())
            .unwrap_or_else(|| bridge.from_id.to_string());
        let to = workspace
            .ref_of(bridge.to_id)
            .map(|reference| reference.to_string())
            .unwrap_or_else(|| bridge.to_id.to_string());
        println!(
            "  bridge {} {} → {}  split={}/{}",
            bridge.relationship_kind, from, to, bridge.split_sizes.0, bridge.split_sizes.1
        );
    }
    for point in &report.articulation_points {
        let reference = workspace
            .ref_of(point.entity_id)
            .map(|value| value.to_string())
            .unwrap_or_default();
        println!(
            "  artic {} {}  degree={}  components_created={}",
            reference, point.value, point.degree, point.components_created
        );
    }
    Ok(())
}

fn graph_centrality_command(
    cli: &Cli,
    query: &str,
    top: Option<usize>,
    directed: bool,
    as_of: Option<&str>,
    known_at: Option<&str>,
    max_marking: Option<&str>,
) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let workspace = load_workspace_as_of_redacted(
        &runtime.store,
        investigation.id,
        as_of,
        known_at,
        max_marking,
    )?;
    let report = crate::query::centrality_view(&workspace, directed, top).map_err(user_err)?;
    if cli.json {
        return print_json(&report);
    }
    println!(
        "CENTRALITY  entities={}  edges={}  max_core={}  iterations={}  converged={}",
        report.entity_count,
        report.edge_count,
        report.max_core,
        report.iterations,
        report.converged
    );
    for entity in &report.entities {
        println!(
            "  {:<6} {:<10} {:<24} deg={}  pr={:.6}  betw={:.4}  core={}",
            entity.reference,
            entity.kind,
            entity.value,
            entity.degree,
            entity.pagerank,
            entity.betweenness,
            entity.core_number
        );
    }
    Ok(())
}

fn graph_communities_command(
    cli: &Cli,
    query: &str,
    min_size: Option<usize>,
    as_of: Option<&str>,
    known_at: Option<&str>,
    max_marking: Option<&str>,
) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let workspace = load_workspace_as_of_redacted(
        &runtime.store,
        investigation.id,
        as_of,
        known_at,
        max_marking,
    )?;
    let report = crate::query::communities_view(&workspace, min_size);
    if cli.json {
        return print_json(&report);
    }
    println!(
        "COMMUNITIES  listed={}  modularity={:.4}  entities={}  edges={}  converged={}",
        report.communities.len(),
        report.modularity,
        report.entity_count,
        report.edge_count,
        report.converged
    );
    for community in &report.communities {
        let members: Vec<String> = community
            .members
            .iter()
            .map(|member| {
                if member.reference.is_empty() {
                    member.value.clone()
                } else {
                    member.reference.clone()
                }
            })
            .collect();
        println!(
            "  #{} size={} internal={} external={} conductance={:.3}  {}",
            community.id,
            community.members.len(),
            community.internal_edges,
            community.external_edges,
            community.conductance,
            members.join(",")
        );
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn graph_pattern_of_life_command(
    cli: &Cli,
    query: &str,
    entity: Option<&str>,
    tz_offset: Option<i32>,
    bucket_secs: Option<u64>,
    z_threshold: Option<f64>,
    as_of: Option<&str>,
    known_at: Option<&str>,
    max_marking: Option<&str>,
) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let workspace = load_workspace_as_of_redacted(
        &runtime.store,
        investigation.id,
        as_of,
        known_at,
        max_marking,
    )?;
    let entity_id = match entity {
        Some(raw) => Some(crate::query::parse_entity_seed(&workspace, raw).map_err(user_err)?),
        None => None,
    };
    let options = crate::model::PatternOfLifeOptions {
        entity_id,
        tz_offset_minutes: tz_offset.unwrap_or(0),
        bucket_secs: bucket_secs.unwrap_or(crate::model::DEFAULT_BUCKET_SECS),
        z_threshold: z_threshold.unwrap_or(crate::model::DEFAULT_Z_THRESHOLD),
        gap_threshold_secs: None,
    };
    let report = crate::query::pattern_of_life_view(&workspace, options).map_err(user_err)?;
    if cli.json {
        return print_json(&report);
    }
    let entity_label = match report.entity_id {
        Some(id) => workspace
            .ref_of(id)
            .map(|reference| reference.to_string())
            .unwrap_or_else(|| id.to_string()),
        None => "case".to_string(),
    };
    println!(
        "PATTERN-OF-LIFE  scope={entity_label}  observations={}  tz_offset={}  entropy={:.3} bits",
        report.observation_count, report.tz_offset_minutes, report.cadence_entropy_bits
    );
    println!("  hour  {}", sparkline_u64(&report.hour_of_day));
    println!("  dow   {}  (Mon..Sun)", sparkline_u64(&report.day_of_week));
    if !report.peak_hours.is_empty() {
        let peaks: Vec<String> = report
            .peak_hours
            .iter()
            .map(|hour| format!("{hour:02}h"))
            .collect();
        println!("  peak_hours  {}", peaks.join(","));
    }
    if !report.peak_days.is_empty() {
        const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
        let peaks: Vec<&str> = report
            .peak_days
            .iter()
            .filter_map(|day| DAYS.get(*day as usize).copied())
            .collect();
        println!("  peak_days   {}", peaks.join(","));
    }
    if let Some(span) = report.active_span {
        println!(
            "  span  {} → {}  days={}  n={}",
            span.first.to_rfc3339(),
            span.last.to_rfc3339(),
            span.active_days,
            span.total_observations
        );
    }
    if report.quiet_gaps.is_empty() {
        println!("  quiet_gaps  (none)");
    } else {
        println!("  quiet_gaps  {}", report.quiet_gaps.len());
        for gap in report.quiet_gaps.iter().take(8) {
            println!(
                "    {} → {}  ({}s)",
                gap.start.to_rfc3339(),
                gap.end.to_rfc3339(),
                gap.duration_secs
            );
        }
    }
    if report.bursts.is_empty() {
        println!("  bursts  (none)");
    } else {
        println!("  bursts  {}", report.bursts.len());
        for burst in report.bursts.iter().take(8) {
            println!(
                "    {}  count={}  z={:.2}  mean={:.2}  entities={}",
                burst.bucket_start.to_rfc3339(),
                burst.count,
                burst.z_score,
                burst.baseline_mean,
                burst.entity_ids.len()
            );
        }
    }
    println!("  note  analytical lead only; never writes the store");
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn graph_co_occurrence_command(
    cli: &Cli,
    query: &str,
    window_secs: Option<u64>,
    min_count: Option<usize>,
    limit: Option<usize>,
    as_of: Option<&str>,
    known_at: Option<&str>,
    max_marking: Option<&str>,
) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let workspace = load_workspace_as_of_redacted(
        &runtime.store,
        investigation.id,
        as_of,
        known_at,
        max_marking,
    )?;
    let options = crate::model::CoOccurrenceOptions {
        window_secs: window_secs.unwrap_or(crate::model::DEFAULT_WINDOW_SECS),
        min_co_occurrences: min_count.unwrap_or(crate::model::DEFAULT_MIN_CO_OCCURRENCES),
        limit: limit.unwrap_or(crate::model::DEFAULT_CO_OCCURRENCE_LIMIT),
    };
    let report = crate::query::co_occurrence_view(&workspace, options).map_err(user_err)?;
    if cli.json {
        return print_json(&report);
    }
    println!(
        "CO-OCCURRENCE  window={}s  min_count={}  pairs={}  (analytical lead; never auto-links)",
        report.window_secs, report.min_co_occurrences, report.pair_count
    );
    for pair in &report.pairs {
        let left = workspace
            .ref_of(pair.entity_a)
            .map(|reference| reference.to_string())
            .unwrap_or_else(|| pair.entity_a.to_string());
        let right = workspace
            .ref_of(pair.entity_b)
            .map(|reference| reference.to_string())
            .unwrap_or_else(|| pair.entity_b.to_string());
        println!(
            "  {left} ↔ {right}  co={}  a={}  b={}  jaccard={:.3}  minΔ={}s  {} → {}",
            pair.co_occurrence_count,
            pair.entity_a_count,
            pair.entity_b_count,
            pair.jaccard,
            pair.min_delta_secs,
            pair.first_co_occurrence.to_rfc3339(),
            pair.last_co_occurrence.to_rfc3339()
        );
    }
    Ok(())
}

fn sparkline_u64(counts: &[u64]) -> String {
    const BARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let max = counts.iter().copied().max().unwrap_or(0);
    if max == 0 {
        return counts.iter().map(|_| BARS[0]).collect();
    }
    counts
        .iter()
        .map(|count| {
            let index = ((*count as f64 / max as f64) * (BARS.len() - 1) as f64).round() as usize;
            BARS[index.min(BARS.len() - 1)]
        })
        .collect()
}

fn graph_diff_command(
    cli: &Cli,
    query: &str,
    from: &str,
    to: &str,
    known_at: Option<&str>,
) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let data = runtime.store.load_investigation(investigation.id)?;
    let known_at = parse_optional_rfc3339(known_at, "--known-at")?;
    let from_query = TemporalQuery::new(parse_rfc3339_arg(from, "--from")?, known_at);
    let to_query = TemporalQuery::new(parse_rfc3339_arg(to, "--to")?, known_at);
    let diff = diff_graph_as_of(&data, from_query, to_query);
    if cli.json {
        return print_json(&diff);
    }
    println!(
        "DIFF  from={from}  to={to}  +rels={}  -rels={}  +assertions={}  -assertions={}  changed_props={}",
        diff.added_relationships.len(),
        diff.removed_relationships.len(),
        diff.added_assertions.len(),
        diff.removed_assertions.len(),
        diff.changed_properties.len()
    );
    for id in &diff.added_relationships {
        println!("  + relationship {id}");
    }
    for id in &diff.removed_relationships {
        println!("  - relationship {id}");
    }
    for id in &diff.added_assertions {
        println!("  + assertion {id}");
    }
    for id in &diff.removed_assertions {
        println!("  - assertion {id}");
    }
    for changed in &diff.changed_properties {
        println!("  ~ property {} {}", changed.entity_id, changed.key);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn graph_motifs_command(
    cli: &Cli,
    query: &str,
    min_star_degree: Option<usize>,
    min_shared_pivots: Option<usize>,
    limit: Option<usize>,
    max_marking: Option<&str>,
    as_of: Option<&str>,
    known_at: Option<&str>,
) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let workspace = load_workspace_as_of(&runtime.store, investigation.id, as_of, known_at)?;
    let options = crate::model::MotifsOptions {
        min_star_degree: min_star_degree.unwrap_or(crate::model::DEFAULT_MIN_STAR_DEGREE),
        min_shared_pivots: min_shared_pivots.unwrap_or(crate::model::DEFAULT_MIN_SHARED_PIVOTS),
        max_motifs: limit.unwrap_or(crate::model::DEFAULT_MAX_MOTIFS),
        max_marking: parse_max_marking(max_marking)?,
    };
    let report = crate::query::motifs_view(&workspace, options).map_err(user_err)?;
    if cli.json {
        return print_json(&report);
    }
    println!(
        "MOTIFS  triangles={}  stars={}  shared_pivots={}  truncated={}",
        report.triangles.len(),
        report.stars.len(),
        report.shared_pivots.len(),
        report.truncated
    );
    for triangle in &report.triangles {
        let labels: Vec<String> = triangle
            .entities
            .iter()
            .map(|entity| {
                if entity.reference.is_empty() {
                    entity.value.clone()
                } else {
                    entity.reference.clone()
                }
            })
            .collect();
        println!(
            "  triangle {}  kinds={}",
            labels.join("–"),
            triangle.relationship_kinds.join(",")
        );
    }
    for star in &report.stars {
        let hub = if star.hub.reference.is_empty() {
            star.hub.value.clone()
        } else {
            star.hub.reference.clone()
        };
        println!(
            "  star hub={} degree={} spokes_listed={}",
            hub,
            star.degree,
            star.spoke_ids.len()
        );
    }
    for motif in &report.shared_pivots {
        let left = if motif.left.reference.is_empty() {
            motif.left.value.clone()
        } else {
            motif.left.reference.clone()
        };
        let right = if motif.right.reference.is_empty() {
            motif.right.value.clone()
        } else {
            motif.right.reference.clone()
        };
        println!(
            "  shared-pivot {} ∩ {}  count={}",
            left, right, motif.shared_pivot_count
        );
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn graph_cycles_command(
    cli: &Cli,
    query: &str,
    directed: bool,
    max_len: Option<usize>,
    limit: Option<usize>,
    max_marking: Option<&str>,
    as_of: Option<&str>,
    known_at: Option<&str>,
) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let workspace = load_workspace_as_of(&runtime.store, investigation.id, as_of, known_at)?;
    let options = crate::model::CyclesOptions {
        directed,
        max_cycle_len: max_len.unwrap_or(crate::model::DEFAULT_MAX_CYCLE_LEN),
        max_cycles: limit.unwrap_or(crate::model::DEFAULT_MAX_CYCLES),
        step_budget: crate::model::DEFAULT_CYCLE_STEP_BUDGET,
        max_marking: parse_max_marking(max_marking)?,
    };
    let report = crate::query::cycles_view(&workspace, options).map_err(user_err)?;
    if cli.json {
        return print_json(&report);
    }
    println!(
        "CYCLES  {}  max_len={}  listed={}  truncated={}",
        if report.directed {
            "directed"
        } else {
            "undirected"
        },
        report.max_cycle_len,
        report.cycles.len(),
        report.truncated
    );
    for cycle in &report.cycles {
        let labels: Vec<String> = cycle
            .entities
            .iter()
            .map(|entity| {
                if entity.reference.is_empty() {
                    entity.value.clone()
                } else {
                    entity.reference.clone()
                }
            })
            .collect();
        println!(
            "  len={}  {}",
            cycle.length,
            labels.join(if cycle.directed { " → " } else { " – " })
        );
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn graph_ego_diff_command(
    cli: &Cli,
    query: &str,
    entity: &str,
    from: &str,
    to: &str,
    depth: Option<usize>,
    as_of_axis: Option<&str>,
    known_at: Option<&str>,
    max_marking: Option<&str>,
) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let workspace = Workspace::new(runtime.store.load_investigation(investigation.id)?);
    let axis = match as_of_axis {
        Some(raw) => crate::model::TemporalAxis::parse(raw).map_err(user_err)?,
        None => crate::model::TemporalAxis::ValidTime,
    };
    let options = crate::model::EgoDiffOptions {
        entity_id: Uuid::nil(),
        from: parse_rfc3339_arg(from, "--from")?,
        to: parse_rfc3339_arg(to, "--to")?,
        depth: depth.unwrap_or(crate::model::DEFAULT_EGO_DEPTH),
        axis,
        known_at: parse_optional_rfc3339(known_at, "--known-at")?,
        max_marking: parse_max_marking(max_marking)?,
    };
    let report = crate::query::ego_diff_view(&workspace, entity, options).map_err(user_err)?;
    if cli.json {
        return print_json(&report);
    }
    println!(
        "EGO-DIFF  seed={}  depth={}  axis={}  +entities={}  -entities={}  +rels={}  -rels={}  ~assertions={}",
        if report.seed.reference.is_empty() {
            report.seed.value.clone()
        } else {
            report.seed.reference.clone()
        },
        report.depth,
        report.axis.as_str(),
        report.counts.added_entities,
        report.counts.removed_entities,
        report.counts.added_relationships,
        report.counts.removed_relationships,
        report.counts.changed_assertions
    );
    for entity in &report.added_entities {
        let label = if entity.reference.is_empty() {
            &entity.value
        } else {
            &entity.reference
        };
        println!("  + entity {label}");
    }
    for entity in &report.removed_entities {
        let label = if entity.reference.is_empty() {
            &entity.value
        } else {
            &entity.reference
        };
        println!("  - entity {label}");
    }
    for change in &report.changed_assertions {
        println!(
            "  ~ assertion {} {}  before={:?}  after={:?}",
            change.entity_id, change.property_key, change.before_values, change.after_values
        );
    }
    Ok(())
}

fn graph_link_command(
    cli: &Cli,
    query: &str,
    from: &str,
    kind: &str,
    to: &str,
    valid_from: Option<&str>,
    valid_to: Option<&str>,
) -> Result<()> {
    let mut runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let data = runtime.store.load_investigation(investigation.id)?;
    let workspace = Workspace::new(data);
    let from_id = crate::query::parse_entity_seed(&workspace, from).map_err(user_err)?;
    let to_id = crate::query::parse_entity_seed(&workspace, to).map_err(user_err)?;
    let valid_from = parse_optional_rfc3339(valid_from, "--valid-from")?;
    let valid_to = parse_optional_rfc3339(valid_to, "--valid-to")?;
    let relationship_id = runtime
        .store
        .link_entities_with_validity(
            investigation.id,
            from_id,
            kind,
            to_id,
            Provenance::Analyst,
            Confidence::Medium,
            &[],
            valid_from,
            valid_to,
        )
        .map_err(user_err)?;
    if cli.json {
        return print_json(&serde_json::json!({ "relationship_id": relationship_id }));
    }
    println!("linked {from} -[{kind}]-> {to}  id={relationship_id}");
    Ok(())
}

fn graph_set_validity_command(
    cli: &Cli,
    query: &str,
    relationship: &str,
    valid_from: Option<&str>,
    valid_to: Option<&str>,
) -> Result<()> {
    let mut runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let data = runtime.store.load_investigation(investigation.id)?;
    let workspace = Workspace::new(data);
    let relationship_id = resolve_relationship_id(&workspace, relationship)?;
    let valid_from = parse_optional_rfc3339(valid_from, "--valid-from")?;
    let valid_to = parse_optional_rfc3339(valid_to, "--valid-to")?;
    let updated = runtime
        .store
        .set_relationship_validity(relationship_id, valid_from, valid_to)
        .map_err(user_err)?;
    if cli.json {
        return print_json(&updated);
    }
    println!(
        "validity R-{}  from={}  to={}",
        updated.seq,
        updated
            .valid_from
            .map(|stamp| stamp.to_rfc3339())
            .unwrap_or_else(|| "∞".into()),
        updated
            .valid_to
            .map(|stamp| stamp.to_rfc3339())
            .unwrap_or_else(|| "∞".into())
    );
    Ok(())
}

fn resolve_relationship_id(workspace: &Workspace, raw: &str) -> Result<Uuid> {
    if let Ok(id) = Uuid::parse_str(raw.trim()) {
        if workspace
            .data
            .relationships
            .iter()
            .any(|item| item.id == id)
        {
            return Ok(id);
        }
        return Err(user_err(format!("unknown relationship {raw}")));
    }
    let reference = raw
        .trim()
        .parse::<crate::model::ShortRef>()
        .map_err(|_| user_err(format!("expected R-n or UUID, got {raw:?}")))?;
    if reference.kind != crate::model::RefKind::Relationship {
        return Err(user_err(format!(
            "expected a relationship ref (R-n), got {raw}"
        )));
    }
    workspace
        .resolve_ref(reference)
        .ok_or_else(|| user_err(format!("unknown relationship {raw}")))
}

#[allow(clippy::too_many_arguments)]
fn search_around_command(
    cli: &Cli,
    query: &str,
    seed: &str,
    hops: Option<u32>,
    kind: Option<&str>,
    link: Option<&str>,
    as_of: Option<&str>,
    known_at: Option<&str>,
) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let investigation = runtime.store.require_investigation(query)?;
    let workspace = load_workspace_as_of(&runtime.store, investigation.id, as_of, known_at)?;
    let kinds = kind
        .map(|value| {
            crate::query::parse_entity_kind_filter(value)
                .map(|kind| vec![kind])
                .map_err(user_err)
        })
        .transpose()?
        .unwrap_or_default();
    let links = link
        .map(|value| vec![value.to_string()])
        .unwrap_or_default();
    let view = crate::query::search_around_view(
        &workspace,
        seed,
        hops.unwrap_or(DEFAULT_SEARCH_HOPS),
        &kinds,
        &links,
    )
    .map_err(user_err)?;
    if cli.json {
        return print_json(&view);
    }
    let theme = cli_theme(cli);
    println!(
        "GRAPH  {} hop(s){}{} nodes{}{} edges",
        view.hops_used,
        theme.glyphs.sep(),
        view.nodes.len(),
        theme.glyphs.sep(),
        view.edges.len()
    );
    if view.nodes.is_empty() {
        println!("  No nodes.");
        return Ok(());
    }
    let mut seen = std::collections::HashSet::new();
    if let Some(root) = view.nodes.first() {
        print_cli_tree_node(&view, &theme, root.object.id, None, "", &mut seen);
    }
    Ok(())
}

fn cli_entity_tag(kind: &str) -> &'static str {
    crate::tui::Glyphs::entity_tag(&EntityKind::parse(kind))
}

fn print_cli_tree_node(
    view: &crate::query::SearchAroundView,
    theme: &crate::tui::Theme,
    id: uuid::Uuid,
    parent: Option<uuid::Uuid>,
    prefix: &str,
    seen: &mut std::collections::HashSet<uuid::Uuid>,
) {
    let Some(node) = view.nodes.iter().find(|node| node.object.id == id) else {
        return;
    };
    let already = !seen.insert(id);
    let glyph = theme.glyphs.provenance(
        crate::model::Provenance::parse(&node.object.provenance)
            .unwrap_or(crate::model::Provenance::Collected),
    );
    let seen_mark = if already { " (seen)" } else { "" };
    if prefix.is_empty() {
        println!(
            "  {} {} {}{seen_mark}",
            cli_entity_tag(&node.object.kind),
            node.object.value,
            glyph
        );
    }
    if already {
        return;
    }
    let mut children: Vec<_> = view
        .edges
        .iter()
        .filter_map(|edge| {
            let other = if edge.from_id == id {
                edge.to_id
            } else if edge.to_id == id {
                edge.from_id
            } else {
                return None;
            };
            if Some(other) == parent {
                return None;
            }
            Some((other, edge))
        })
        .collect();
    children.sort_by(|left, right| left.1.kind.cmp(&right.1.kind));
    let count = children.len();
    for (index, (child, edge)) in children.into_iter().enumerate() {
        let last = index + 1 == count;
        let branch = if theme.glyphs.ascii {
            if last { "`- " } else { "|- " }
        } else if last {
            "└─ "
        } else {
            "├─ "
        };
        let pad = if last {
            "   "
        } else if theme.glyphs.ascii {
            "|  "
        } else {
            "│  "
        };
        let next = format!("{prefix}{pad}");
        let child_node = view.nodes.iter().find(|node| node.object.id == child);
        let child_seen = seen.contains(&child);
        let label = child_node
            .map(|node| node.object.value.as_str())
            .unwrap_or("?");
        let kind = child_node
            .map(|node| cli_entity_tag(&node.object.kind))
            .unwrap_or("UNK");
        let glyph = child_node
            .map(|node| {
                theme.glyphs.provenance(
                    crate::model::Provenance::parse(&node.object.provenance)
                        .unwrap_or(crate::model::Provenance::Collected),
                )
            })
            .unwrap_or("?");
        let mark = if child_seen { " (seen)" } else { "" };
        println!("{prefix}{branch}{} {kind} {label} {glyph}{mark}", edge.kind);
        if !child_seen {
            print_cli_tree_node(view, theme, child, Some(id), &next, seen);
        }
    }
}

fn resolve_command(cli: &Cli, command: &ResolveCommand) -> Result<()> {
    match command {
        ResolveCommand::Suggest { investigation } => {
            let runtime = Runtime::load(cli)?;
            let investigation = runtime.store.require_investigation(investigation)?;
            let data = runtime.store.load_investigation(investigation.id)?;
            let workspace = Workspace::new(data);
            let views = crate::query::resolution_suggestion_views(&workspace);
            if cli.json {
                return print_json(&views);
            }
            if views.is_empty() {
                println!("No resolution suggestions.");
                return Ok(());
            }
            for view in &views {
                let refs: Vec<String> = view
                    .entities
                    .iter()
                    .map(|entity| entity.reference.clone())
                    .collect();
                println!(
                    "SUGGEST  score {}  {}  {}",
                    view.score,
                    view.rule,
                    refs.join(" + ")
                );
                println!("  reason    {}", view.reason);
                for evidence in &view.evidence {
                    println!("  evidence  {}", evidence.display_line());
                }
                if view.conflicts.is_empty() {
                    println!("  conflicts none");
                } else {
                    println!(
                        "  conflicts {} key(s) with competing values (preserved on merge)",
                        view.conflicts.len()
                    );
                    for conflict in &view.conflicts {
                        let values: Vec<&str> = conflict
                            .assertions
                            .iter()
                            .map(|item| item.value.as_str())
                            .collect::<std::collections::BTreeSet<_>>()
                            .into_iter()
                            .collect();
                        println!("    {} → {}", conflict.key, values.join(" | "));
                    }
                }
            }
            Ok(())
        }
        ResolveCommand::Propose {
            investigation,
            entities,
            reason,
        } => {
            let mut runtime = Runtime::load(cli)?;
            let investigation = runtime.store.require_investigation(investigation)?;
            if entities.len() < 2 {
                return Err(user_err("propose needs at least two entity refs"));
            }
            let action = AgentAction::ProposeResolve {
                entities: entities.clone(),
                reason: reason.clone().unwrap_or_default(),
            };
            let proposals = crate::query::propose_actions(
                &mut runtime.store,
                investigation.id,
                "cli",
                vec![action],
            )
            .map_err(user_err)?;
            print_json(&proposals)
        }
        ResolveCommand::Merge {
            investigation,
            entities,
            reason,
            dry_run,
        } => {
            let mut runtime = Runtime::load(cli)?;
            let investigation = runtime.store.require_investigation(investigation)?;
            let data = runtime.store.load_investigation(investigation.id)?;
            let workspace = Workspace::new(data);
            let mut ids = Vec::new();
            for raw in entities {
                ids.push(resolve_entity_query(&workspace, raw)?);
            }
            if ids.len() < 2 {
                return Err(user_err("merge needs at least two distinct entities"));
            }
            let conflicts = runtime
                .store
                .preview_merge_conflicts(&ids)
                .map_err(user_err)?;
            if *dry_run {
                if cli.json {
                    return print_json(&serde_json::json!({
                        "dry_run": true,
                        "entity_ids": ids,
                        "canonical_id": ids[0],
                        "reason": reason.as_deref().unwrap_or("cli merge"),
                        "conflicts": conflicts,
                    }));
                }
                println!(
                    "Dry-run merge of {} entities (canonical {}). Nothing written.",
                    ids.len(),
                    workspace
                        .ref_of(ids[0])
                        .map(|reference| reference.to_string())
                        .unwrap_or_else(|| ids[0].to_string())
                );
                if conflicts.is_empty() {
                    println!("No competing property assertions.");
                } else {
                    println!(
                        "Warning: {} conflicting property key(s) would be preserved on the survivor.",
                        conflicts.len()
                    );
                    print_property_conflicts_text(&workspace, &conflicts);
                }
                return Ok(());
            }
            if !confirm_write(cli, "Merge these entities? This writes a resolution bag.")? {
                return Err(user_err("cancelled; nothing written"));
            }
            let canonical = ids[0];
            let actor = runtime.store.identity().user_id.clone();
            let resolution = runtime.store.resolve_entities(
                investigation.id,
                &ids,
                canonical,
                reason.as_deref().unwrap_or("cli merge"),
                &actor,
            )?;
            let post_conflicts = runtime
                .store
                .entity_conflicts(resolution.canonical_id)
                .map_err(user_err)?;
            if cli.json {
                return print_json(&serde_json::json!({
                    "resolution": resolution,
                    "conflicts": post_conflicts,
                }));
            }
            println!(
                "Merged {} into {}",
                ids.len(),
                workspace
                    .ref_of(resolution.canonical_id)
                    .map(|reference| reference.to_string())
                    .unwrap_or_else(|| canonical.to_string())
            );
            if !post_conflicts.is_empty() {
                println!(
                    "Warning: {} conflicting property key(s) preserved on the survivor. Inspect with `bastion entity conflicts` and resolve via assert_property.",
                    post_conflicts.len()
                );
                print_property_conflicts_text(&workspace, &post_conflicts);
            }
            Ok(())
        }
        ResolveCommand::Unresolve {
            investigation,
            target,
        } => {
            let mut runtime = Runtime::load(cli)?;
            let investigation = runtime.store.require_investigation(investigation)?;
            let data = runtime.store.load_investigation(investigation.id)?;
            let workspace = Workspace::new(data);
            let resolution_id = if let Ok(reference) = target.parse::<crate::model::ShortRef>()
                && reference.kind == crate::model::RefKind::Resolution
            {
                workspace
                    .resolve_ref(reference)
                    .ok_or_else(|| user_err(format!("unknown resolution {target}")))?
            } else {
                let entity_id = resolve_entity_query(&workspace, target)?;
                workspace
                    .latest_active_resolution(entity_id)
                    .map(|resolution| resolution.id)
                    .ok_or_else(|| user_err(format!("no active resolution for {target}")))?
            };
            if !confirm_write(cli, "Unresolve this bag? This writes.")? {
                return Err(user_err("cancelled; nothing written"));
            }
            let actor = runtime.store.identity().user_id.clone();
            runtime.store.unresolve_entities(resolution_id, &actor)?;
            println!("Unresolved {target}");
            Ok(())
        }
        ResolveCommand::Merges { investigation } => {
            let runtime = Runtime::load(cli)?;
            let investigation = runtime.store.require_investigation(investigation)?;
            let merges = runtime.store.list_entity_merges(investigation.id)?;
            if cli.json {
                return print_json(&merges);
            }
            if merges.is_empty() {
                println!("No merge ledger rows.");
                return Ok(());
            }
            for merge in &merges {
                let status = if merge.is_active() {
                    "Active"
                } else {
                    "Unmerged"
                };
                println!(
                    "{status:<8} {}  kept={}  absorbed={}  reason={}",
                    merge.id, merge.kept_entity_id, merge.absorbed_entity_id, merge.reason
                );
            }
            Ok(())
        }
        ResolveCommand::Unmerge {
            investigation,
            merge_id,
            reason,
        } => {
            let mut runtime = Runtime::load(cli)?;
            let investigation = runtime.store.require_investigation(investigation)?;
            let merge_id = uuid::Uuid::parse_str(merge_id.trim())
                .map_err(|error| user_err(format!("invalid merge id: {error}")))?;
            if !confirm_write(cli, "Unmerge this ledger row? This writes.")? {
                return Err(user_err("cancelled; nothing written"));
            }
            let actor = runtime.store.identity().user_id.clone();
            let result = runtime.store.unmerge_entity_merge(
                investigation.id,
                merge_id,
                &actor,
                reason.as_deref(),
            )?;
            if cli.json {
                return print_json(&result);
            }
            println!(
                "Unmerged {} → restored {}",
                result.merge.id, result.restored_entity.id
            );
            Ok(())
        }
        ResolveCommand::Reject {
            investigation,
            entity_a,
            entity_b,
            reason,
        } => {
            let mut runtime = Runtime::load(cli)?;
            let investigation = runtime.store.require_investigation(investigation)?;
            let data = runtime.store.load_investigation(investigation.id)?;
            let workspace = Workspace::new(data);
            let left = resolve_entity_query(&workspace, entity_a)?;
            let right = resolve_entity_query(&workspace, entity_b)?;
            let rejection = runtime
                .store
                .reject_resolution_pair(investigation.id, left, right, reason.as_deref())
                .map_err(user_err)?;
            if cli.json {
                return print_json(&rejection);
            }
            println!(
                "Rejected {} and {} as not the same identity",
                workspace
                    .ref_of(rejection.entity_a)
                    .map(|reference| reference.to_string())
                    .unwrap_or_else(|| rejection.entity_a.to_string()),
                workspace
                    .ref_of(rejection.entity_b)
                    .map(|reference| reference.to_string())
                    .unwrap_or_else(|| rejection.entity_b.to_string())
            );
            Ok(())
        }
    }
}

async fn serve_command(
    cli: &Cli,
    bind: Option<&str>,
    token: Option<&str>,
    allow_non_loopback: bool,
) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let token = resolve_api_token(token);
    let mut options =
        crate::api::ServeOptions::from_config(&runtime.config.api, bind, token.as_deref())
            .map_err(user_err)?;
    options.allow_non_loopback = allow_non_loopback;
    options.config = runtime.config;
    crate::api::serve(runtime.store, options).await
}

async fn ui_command(
    cli: &Cli,
    bind: &str,
    case: Option<&str>,
    token: Option<&str>,
    no_open: bool,
    allow_non_loopback: bool,
) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let token = resolve_api_token(token);
    let mut options =
        crate::api::ServeOptions::from_config(&runtime.config.api, Some(bind), token.as_deref())
            .map_err(user_err)?;
    options.allow_non_loopback = allow_non_loopback;
    options.ui_mode = true;
    options.default_case = case.map(str::to_string);
    options.config = runtime.config;
    let url = format!("http://{}", options.bind);
    let open_url = match case {
        Some(name) => format!("{url}/?case={}", urlencoding_lite(name)),
        None => url.clone(),
    };
    if !no_open && should_open_browser() {
        let _ = open_system_browser(&open_url);
    }
    crate::api::serve(runtime.store, options).await
}

fn resolve_api_token(cli_token: Option<&str>) -> Option<String> {
    if let Some(token) = cli_token.map(str::trim).filter(|value| !value.is_empty()) {
        return Some(token.to_string());
    }
    crate::paths::api_token_from_env()
}

fn should_open_browser() -> bool {
    if std::env::var_os("CI").is_some() {
        return false;
    }
    if std::env::var_os("DISPLAY").is_none()
        && std::env::var_os("WAYLAND_DISPLAY").is_none()
        && cfg!(target_os = "linux")
    {
        return false;
    }
    true
}

fn open_system_browser(url: &str) -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(url)
            .spawn()
            .map_err(|error| user_err(format!("could not open browser: {error}")))?;
        return Ok(());
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn()
            .map_err(|error| user_err(format!("could not open browser: {error}")))?;
        return Ok(());
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map_err(|error| user_err(format!("could not open browser: {error}")))?;
        Ok(())
    }
}

fn urlencoding_lite(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn bench_command(cli: &Cli, sizes: Option<&str>) -> Result<()> {
    let mut runtime = Runtime::load(cli)?;
    let counts = parse_bench_sizes(sizes)?;
    let mut rows = Vec::new();
    for count in counts {
        rows.push(run_bench_size(&mut runtime.store, count)?);
    }
    print_json(&rows)
}

fn parse_bench_sizes(sizes: Option<&str>) -> Result<Vec<usize>> {
    let raw = sizes.unwrap_or("1000,10000,100000");
    let mut counts = Vec::new();
    for part in raw.split(',') {
        let count: usize = part
            .trim()
            .parse()
            .map_err(|_| user_err(format!("invalid bench size {part:?}")))?;
        if count == 0 {
            return Err(user_err("bench size must be > 0"));
        }
        counts.push(count);
    }
    Ok(counts)
}

fn run_bench_size(store: &mut Store, entity_count: usize) -> Result<serde_json::Value> {
    let name = format!("bench-{entity_count}");
    if store.find_investigation(&name)?.is_some() {
        // Unique name per run so repeated benches do not collide.
    }
    let unique = format!("{name}-{}", Uuid::new_v4().simple());
    let investigation = store.create_investigation(&unique, "scale fixture")?;
    let seed_started = std::time::Instant::now();
    store.seed_scale_graph(investigation.id, entity_count)?;
    let seed_ms = seed_started.elapsed().as_secs_f64() * 1000.0;
    let load_started = std::time::Instant::now();
    let data = store.load_investigation(investigation.id)?;
    let load_ms = load_started.elapsed().as_secs_f64() * 1000.0;
    let index_started = std::time::Instant::now();
    let mut workspace = Workspace::new(data);
    let index_ms = index_started.elapsed().as_secs_f64() * 1000.0;
    let seed_id = workspace.data.entities.first().map(|entity| entity.id);
    let search_ms = if let Some(seed_id) = seed_id {
        let started = std::time::Instant::now();
        let query = crate::model::SearchAroundQuery::new(vec![seed_id], 2);
        let _ = crate::model::search_around(&workspace.data, &query);
        started.elapsed().as_secs_f64() * 1000.0
    } else {
        0.0
    };
    let patch_started = std::time::Instant::now();
    let finding = store.create_finding(crate::storage::NewFinding {
        investigation_id: investigation.id,
        page_id: None,
        title: "bench finding".into(),
        details: String::new(),
        confidence: crate::model::Confidence::Low,
        provenance: crate::model::Provenance::Analyst,
        source_ids: Vec::new(),
    })?;
    workspace.apply_delta(crate::model::WorkspaceDelta {
        findings: vec![finding],
        ..crate::model::WorkspaceDelta::default()
    });
    let patch_ms = patch_started.elapsed().as_secs_f64() * 1000.0;
    let reload_started = std::time::Instant::now();
    let _ = store.load_investigation(investigation.id)?;
    let reload_ms = reload_started.elapsed().as_secs_f64() * 1000.0;
    Ok(serde_json::json!({
        "entities": entity_count,
        "seed_ms": seed_ms,
        "load_ms": load_ms,
        "index_ms": index_ms,
        "search_around_2hop_ms": search_ms,
        "incremental_finding_patch_ms": patch_ms,
        "full_reload_ms": reload_ms,
        "ui_mutation_budget_ms": 50,
    }))
}

fn resolve_entity_query(workspace: &Workspace, query: &str) -> Result<uuid::Uuid> {
    if let Ok(uuid) = uuid::Uuid::parse_str(query) {
        if workspace.entity(uuid).is_some() {
            return Ok(uuid);
        }
        return Err(user_err(format!("unknown entity {query}")));
    }
    if let Ok(reference) = query.parse::<crate::model::ShortRef>()
        && let Some(id) = workspace.resolve_ref(reference)
    {
        return Ok(id);
    }
    Err(user_err(format!(
        "unknown entity {query:?}; use a UUID or short ref such as E-1"
    )))
}

fn doctor(cli: &Cli) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    let tools = ToolRegistry::detect(&runtime.config.tools);
    let checks = crate::doctor::run(
        &runtime.config,
        &runtime.paths,
        Some(&runtime.store),
        &tools,
    );
    let failed = checks
        .iter()
        .any(|check| check.status == crate::doctor::CheckStatus::Warn);
    if cli.json {
        print_json(&checks)?;
        if failed {
            return Err(user_err("doctor reported warnings"));
        }
        return Ok(());
    }
    for check in checks {
        println!(
            "{:<16} {:<8} {}",
            check.name,
            check.status.symbol(),
            check.detail
        );
    }
    if failed {
        return Err(user_err("doctor reported warnings"));
    }
    Ok(())
}

fn format_glance_buckets(
    counts: &crate::app::case::GlanceCounts,
    theme: &crate::tui::Theme,
) -> String {
    let parts: Vec<String> = counts
        .nonzero_buckets()
        .into_iter()
        .map(|(provenance, count)| format!("{} {count}", theme.glyphs.provenance(provenance)))
        .collect();
    if parts.is_empty() {
        "none".into()
    } else {
        parts.join("  ")
    }
}

fn show_config(cli: &Cli) -> Result<()> {
    let runtime = Runtime::load(cli)?;
    if cli.json {
        return print_json(&serde_json::json!({
            "config": runtime.paths.config_file.display().to_string(),
            "data": runtime.paths.data_dir.display().to_string(),
            "database": runtime.paths.database().display().to_string(),
            "logs": runtime.paths.log_dir().display().to_string(),
        }));
    }
    println!("config    {}", runtime.paths.config_file.display());
    println!("data      {}", runtime.paths.data_dir.display());
    println!("database  {}", runtime.paths.database().display());
    println!("logs      {}", runtime.paths.log_dir().display());
    Ok(())
}

fn parse_watch_interval(seconds: u64) -> Result<u64> {
    if seconds > crate::config::MAX_WATCH_INTERVAL_SECONDS {
        return Err(user_err(format!(
            "watch interval {seconds} seconds is too large; maximum is {} seconds",
            crate::config::MAX_WATCH_INTERVAL_SECONDS
        )));
    }
    Ok(seconds.max(1))
}

fn parse_cooccur_window(hours: u64) -> Result<chrono::Duration> {
    if hours > crate::model::MAX_WINDOW_HOURS {
        return Err(user_err(format!(
            "co-occurrence window {hours} hours is too large; maximum is {} hours",
            crate::model::MAX_WINDOW_HOURS
        )));
    }
    chrono::Duration::try_hours(hours as i64).ok_or_else(|| {
        user_err(format!(
            "co-occurrence window {hours} hours is too large; maximum is {} hours",
            crate::model::MAX_WINDOW_HOURS
        ))
    })
}

fn parse_target(kind_or_target: &str, target: Option<&str>) -> Result<Target> {
    if let Some(value) = target {
        let kind = TargetKind::parse(kind_or_target)
            .ok_or_else(|| user_err(format!("unknown target kind {kind_or_target:?}")))?;
        Target::parse(kind, value).map_err(user_err)
    } else {
        Target::guess(kind_or_target).map_err(user_err)
    }
}

fn truncate(text: &str, width: usize, ascii: bool) -> String {
    crate::tui::widgets::ellipsize(text, width, ascii)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn clap_definition_is_valid() {
        Cli::command().debug_assert();
    }

    #[test]
    fn help_uses_bastion_branding() {
        let help = Cli::command().render_help().to_string();
        assert!(help.contains("Bastion"), "{help}");
        assert!(help.contains("Ontology Workbench"), "{help}");
    }

    #[test]
    fn parses_geojson_and_cooccur_and_export_format() {
        let geojson = Cli::try_parse_from(["os-int", "geojson", "Case", "-o", "out.geojson"])
            .expect("geojson");
        assert!(matches!(geojson.command, Some(Command::Geojson { .. })));
        let cooccur =
            Cli::try_parse_from(["os-int", "cooccur", "Case", "--window", "12"]).expect("cooccur");
        assert!(matches!(
            cooccur.command,
            Some(Command::Cooccur {
                window: Some(12),
                ..
            })
        ));
        let export = Cli::try_parse_from([
            "os-int",
            "export",
            "Case",
            "--format",
            "geojson",
            "-o",
            "out.geojson",
        ])
        .expect("export");
        match export.command {
            Some(Command::Export { format, .. }) => assert_eq!(format, "geojson"),
            other => panic!("expected export {other:?}"),
        }
        let stix = Cli::try_parse_from(["os-int", "export", "Case", "--format", "stix"])
            .expect("stix export");
        match stix.command {
            Some(Command::Export { format, .. }) => assert_eq!(format, "stix"),
            other => panic!("expected export {other:?}"),
        }
        let get = Cli::try_parse_from(["os-int", "get", "Case", "E-1"]).expect("get");
        assert!(matches!(get.command, Some(Command::Get { .. })));
        let around = Cli::try_parse_from(["os-int", "search-around", "Case", "E-1", "--hops", "2"])
            .expect("search-around");
        assert!(matches!(
            around.command,
            Some(Command::SearchAround { hops: Some(2), .. })
        ));
        let graph_path = Cli::try_parse_from([
            "os-int",
            "graph",
            "path",
            "Case",
            "E-1",
            "E-2",
            "--directed",
            "--max-hops",
            "4",
            "--max-paths",
            "2",
        ])
        .expect("graph path");
        assert!(matches!(
            graph_path.command,
            Some(Command::Graph {
                command: GraphCommand::Path {
                    directed: true,
                    max_hops: Some(4),
                    max_paths: Some(2),
                    ..
                }
            })
        ));
        let graph_bridges =
            Cli::try_parse_from(["os-int", "graph", "bridges", "Case"]).expect("graph bridges");
        assert!(matches!(
            graph_bridges.command,
            Some(Command::Graph {
                command: GraphCommand::Bridges { .. }
            })
        ));
        let graph_predict = Cli::try_parse_from([
            "os-int",
            "graph",
            "predict",
            "Case",
            "--entity",
            "E-1",
            "--min-common",
            "2",
            "--limit",
            "10",
        ])
        .expect("graph predict");
        assert!(matches!(
            graph_predict.command,
            Some(Command::Graph {
                command: GraphCommand::Predict {
                    entity: Some(ref entity),
                    min_common: Some(2),
                    limit: Some(10),
                    ..
                }
            }) if entity == "E-1"
        ));
        let graph_centrality = Cli::try_parse_from([
            "os-int",
            "graph",
            "centrality",
            "Case",
            "--top",
            "5",
            "--directed",
            "--max-marking",
            "tlp-green",
        ])
        .expect("graph centrality");
        assert!(matches!(
            graph_centrality.command,
            Some(Command::Graph {
                command: GraphCommand::Centrality {
                    top: Some(5),
                    directed: true,
                    max_marking: Some(ref marking),
                    ..
                }
            }) if marking == "tlp-green"
        ));
        let graph_communities =
            Cli::try_parse_from(["os-int", "graph", "communities", "Case", "--min-size", "2"])
                .expect("graph communities");
        assert!(matches!(
            graph_communities.command,
            Some(Command::Graph {
                command: GraphCommand::Communities {
                    min_size: Some(2),
                    ..
                }
            })
        ));
        let graph_pol = Cli::try_parse_from([
            "os-int",
            "graph",
            "pattern-of-life",
            "Case",
            "--entity",
            "E-1",
            "--tz-offset",
            "60",
            "--bucket-secs",
            "3600",
            "--z-threshold",
            "2.5",
            "--max-marking",
            "tlp-green",
        ])
        .expect("graph pattern-of-life");
        assert!(matches!(
            graph_pol.command,
            Some(Command::Graph {
                command: GraphCommand::PatternOfLife {
                    entity: Some(ref entity),
                    tz_offset: Some(60),
                    bucket_secs: Some(3600),
                    z_threshold: Some(z),
                    max_marking: Some(ref marking),
                    ..
                }
            }) if entity == "E-1" && (z - 2.5).abs() < f64::EPSILON && marking == "tlp-green"
        ));
        let graph_co = Cli::try_parse_from([
            "os-int",
            "graph",
            "co-occurrence",
            "Case",
            "--window-secs",
            "1800",
            "--min-count",
            "3",
            "--limit",
            "10",
        ])
        .expect("graph co-occurrence");
        assert!(matches!(
            graph_co.command,
            Some(Command::Graph {
                command: GraphCommand::CoOccurrence {
                    window_secs: Some(1800),
                    min_count: Some(3),
                    limit: Some(10),
                    ..
                }
            })
        ));
        let graph_motifs = Cli::try_parse_from([
            "os-int",
            "graph",
            "motifs",
            "Case",
            "--min-star-degree",
            "4",
            "--min-shared-pivots",
            "3",
            "--limit",
            "10",
            "--max-marking",
            "tlp-green",
        ])
        .expect("graph motifs");
        assert!(matches!(
            graph_motifs.command,
            Some(Command::Graph {
                command: GraphCommand::Motifs {
                    min_star_degree: Some(4),
                    min_shared_pivots: Some(3),
                    limit: Some(10),
                    max_marking: Some(ref marking),
                    ..
                }
            }) if marking == "tlp-green"
        ));
        let graph_cycles = Cli::try_parse_from([
            "os-int",
            "graph",
            "cycles",
            "Case",
            "--undirected",
            "--max-len",
            "4",
            "--limit",
            "20",
        ])
        .expect("graph cycles");
        assert!(matches!(
            graph_cycles.command,
            Some(Command::Graph {
                command: GraphCommand::Cycles {
                    undirected: true,
                    max_len: Some(4),
                    limit: Some(20),
                    ..
                }
            })
        ));
        let graph_ego = Cli::try_parse_from([
            "os-int",
            "graph",
            "ego-diff",
            "Case",
            "E-1",
            "--from",
            "2024-01-01T00:00:00Z",
            "--to",
            "2024-06-01T00:00:00Z",
            "--depth",
            "3",
            "--as-of-axis",
            "valid_time",
        ])
        .expect("graph ego-diff");
        assert!(matches!(
            graph_ego.command,
            Some(Command::Graph {
                command: GraphCommand::EgoDiff {
                    depth: Some(3),
                    as_of_axis: Some(ref axis),
                    ..
                }
            }) if axis == "valid_time"
        ));
        let pivot_lookup = Cli::try_parse_from([
            "os-int",
            "pivot",
            "lookup",
            "EXAMPLE.COM.",
            "--kind",
            "domain",
            "--max-marking",
            "tlp-green",
        ])
        .expect("pivot lookup");
        assert!(matches!(
            pivot_lookup.command,
            Some(Command::Pivot {
                command: PivotCommand::Lookup {
                    kind: Some(ref kind),
                    max_marking: Some(ref marking),
                    ..
                }
            }) if kind == "domain" && marking == "tlp-green"
        ));
        let pivot_overlaps = Cli::try_parse_from([
            "os-int",
            "pivot",
            "overlaps",
            "--case",
            "Case",
            "--kind",
            "domain",
            "--min-cases",
            "3",
            "--limit",
            "5",
            "--max-marking",
            "tlp:amber",
        ])
        .expect("pivot overlaps");
        assert!(matches!(
            pivot_overlaps.command,
            Some(Command::Pivot {
                command: PivotCommand::Overlaps {
                    case: Some(ref case),
                    kind: Some(ref kind),
                    min_cases: Some(3),
                    limit: Some(5),
                    max_marking: Some(ref marking),
                }
            }) if case == "Case" && kind == "domain" && marking == "tlp:amber"
        ));
        let search = Cli::try_parse_from([
            "os-int",
            "search",
            "Case",
            "example.com",
            "--kind",
            "entity",
            "--limit",
            "10",
        ])
        .expect("search");
        assert!(matches!(
            search.command,
            Some(Command::Search {
                kind: Some(ref kind),
                limit: Some(10),
                ..
            }) if kind == "entity"
        ));
        let conflicts = Cli::try_parse_from(["os-int", "entity", "conflicts", "Case", "E-1"])
            .expect("conflicts");
        assert!(matches!(
            conflicts.command,
            Some(Command::Entity {
                command: EntityCommand::Conflicts { .. }
            })
        ));
        let suggest = Cli::try_parse_from(["os-int", "--json", "resolve", "suggest", "Case"])
            .expect("suggest");
        assert!(suggest.json);
        assert!(matches!(
            suggest.command,
            Some(Command::Resolve {
                command: ResolveCommand::Suggest { .. }
            })
        ));
        let dry_merge = Cli::try_parse_from([
            "os-int",
            "--json",
            "resolve",
            "merge",
            "Case",
            "E-1",
            "E-2",
            "--dry-run",
        ])
        .expect("dry merge");
        match dry_merge.command {
            Some(Command::Resolve {
                command: ResolveCommand::Merge { dry_run, .. },
            }) => assert!(dry_run),
            other => panic!("expected dry-run merge {other:?}"),
        }
        let serve =
            Cli::try_parse_from(["os-int", "serve", "--bind", "127.0.0.1:0"]).expect("serve");
        match serve.command {
            Some(Command::Serve {
                allow_non_loopback, ..
            }) => assert!(!allow_non_loopback),
            other => panic!("expected serve {other:?}"),
        }
        let ui = Cli::try_parse_from([
            "os-int",
            "ui",
            "--bind",
            "127.0.0.1:8787",
            "--case",
            "Example Corp",
            "--no-open",
        ])
        .expect("ui");
        match ui.command {
            Some(Command::Ui {
                ref bind,
                ref case,
                no_open,
                allow_non_loopback,
                ..
            }) => {
                assert_eq!(bind, "127.0.0.1:8787");
                assert_eq!(case.as_deref(), Some("Example Corp"));
                assert!(no_open);
                assert!(!allow_non_loopback);
            }
            other => panic!("expected ui {other:?}"),
        }
        let plain = Cli::try_parse_from(["os-int", "--plain"]).expect("plain");
        assert!(plain.plain);
        let review = Cli::try_parse_from(["os-int", "--yes", "review", "accept", "Case", "X-1"])
            .expect("review accept");
        assert!(review.yes);
        match review.command {
            Some(Command::Review {
                command: ReviewCommand::Accept { reference, .. },
            }) => assert_eq!(reference, "X-1"),
            other => panic!("expected review accept {other:?}"),
        }
        let case = Cli::try_parse_from(["os-int", "--json", "case", "Case"]).expect("case");
        assert!(case.json);
        assert!(matches!(case.command, Some(Command::Case { .. })));
        let preview =
            Cli::try_parse_from(["os-int", "theme", "preview", "--all"]).expect("preview");
        match preview.command {
            Some(Command::Theme {
                command: ThemeCommand::Preview { all, name },
            }) => {
                assert!(all);
                assert!(name.is_none());
            }
            other => panic!("expected theme preview {other:?}"),
        }
        let named =
            Cli::try_parse_from(["os-int", "theme", "preview", "phosphor"]).expect("named theme");
        match named.command {
            Some(Command::Theme {
                command: ThemeCommand::Preview { name, all },
            }) => {
                assert_eq!(name.as_deref(), Some("phosphor"));
                assert!(!all);
            }
            other => panic!("expected theme preview {other:?}"),
        }
        for name in ["unknown", "default", "high-contrast"] {
            let cli = Cli::try_parse_from(["os-int", "theme", "preview", name]).expect("parse");
            let error = match &cli.command {
                Some(Command::Theme { command }) => theme_command(&cli, command).expect_err(name),
                other => panic!("expected theme {other:?}"),
            };
            let text = error.to_string();
            assert!(text.contains("unknown theme"), "{text}");
            assert!(text.contains("dark"), "{text}");
            assert!(text.contains("phosphor"), "{text}");
        }
        let exposed = Cli::try_parse_from([
            "os-int",
            "serve",
            "--bind",
            "0.0.0.0:8743",
            "--allow-non-loopback",
        ])
        .expect("allow");
        match exposed.command {
            Some(Command::Serve {
                allow_non_loopback, ..
            }) => assert!(allow_non_loopback),
            other => panic!("expected serve {other:?}"),
        }
    }

    #[test]
    fn parses_collect_kind_and_value() {
        let actual = parse_target("domain", Some("Example.COM")).expect("target");
        assert_eq!(actual, Target::Domain("example.com".into()));
    }

    #[test]
    fn guesses_a_bare_domain() {
        let actual = parse_target("example.com", None).expect("guess");
        assert_eq!(actual, Target::Domain("example.com".into()));
    }

    #[test]
    fn user_errors_have_no_location_noise() {
        let error = user_err("no investigation named \"Never Created\"");
        let rendered = format_cli_error(&error);
        assert!(
            !rendered.contains("Location"),
            "user errors must not include color-eyre Location noise: {rendered}"
        );
        assert!(rendered.contains("Never Created"));
    }

    #[test]
    fn playbook_target_help_does_not_claim_to_create() {
        let run = Cli::command()
            .find_subcommand("playbook")
            .expect("playbook")
            .find_subcommand("run")
            .expect("run")
            .clone()
            .render_long_help()
            .to_string();
        assert!(!run.to_ascii_lowercase().contains("creates one"), "{run}");
        assert!(run.contains("Seed value of the playbook's type"), "{run}");
    }

    #[test]
    fn concurrent_playbook_job_cap_refuses_a_second_run() {
        let store = Store::open_in_memory().expect("store");
        refuse_if_playbook_busy(&store).expect("idle");
        let timestamp = now();
        let mut job = JobRecord {
            id: Uuid::new_v4(),
            investigation_id: None,
            seq: 0,
            kind: "playbook:domain-infra".into(),
            label: "Domain infrastructure".into(),
            description: "cap".into(),
            status: JobStatus::Running,
            program: None,
            args: Vec::new(),
            created_at: timestamp,
            started_at: Some(timestamp),
            finished_at: None,
            progress: None,
            log: String::new(),
            stderr: String::new(),
            result: None,
            error: None,
            page_id: None,
        };
        store.insert_job(&mut job).expect("insert");
        assert_eq!(store.active_playbook_job_count().expect("count"), 1);
        let error = refuse_if_playbook_busy(&store).expect_err("cap");
        let rendered = format_cli_error(&error);
        assert!(rendered.contains("already running"));
        assert!(!rendered.contains("Location"));
    }

    #[tokio::test]
    async fn dry_run_does_not_insert_a_new_investigation_name() {
        let directory = tempfile::tempdir().expect("tempdir");
        let config = directory.path().join("config.toml");
        let data = directory.path().join("data");
        let cli = Cli::try_parse_from([
            "os-int",
            "--config",
            config.to_str().expect("utf-8"),
            "--data-dir",
            data.to_str().expect("utf-8"),
            "playbook",
            "run",
            "domain-infra",
            "--investigation",
            "Never Created",
            "--target",
            "example.com",
            "--dry-run",
        ])
        .expect("parse");
        let error = run_with(cli).await.expect_err("missing case");
        let rendered = format_cli_error(&error);
        assert!(
            !rendered.contains("Location"),
            "dry-run missing-case error must be a clean user error: {rendered}"
        );
        assert!(
            error.to_string().contains("Never Created")
                || error.to_string().contains("no investigation"),
            "{error}"
        );
        let paths = AppPaths::new(config, data);
        let store = Store::open(&paths.database()).expect("store");
        assert!(
            store
                .find_investigation("Never Created")
                .expect("lookup")
                .is_none()
        );
        assert!(store.list_investigations().expect("list").is_empty());
    }

    #[test]
    fn huge_watch_interval_is_a_user_error() {
        let error = parse_watch_interval(u64::MAX).expect_err("too large");
        let text = error.to_string();
        assert!(
            text.contains("too large") || text.contains("interval"),
            "{text}"
        );
        assert!(!text.contains("panic"), "{text}");
        assert_eq!(parse_watch_interval(30).expect("ok"), 30);
        assert_eq!(parse_watch_interval(0).expect("zero becomes 1"), 1);
        let cli = Cli::try_parse_from([
            "os-int",
            "watch",
            "playbook",
            "--playbook",
            "domain-infra",
            "--investigation",
            "Case",
            "--interval",
            "18446744073709551615",
        ])
        .expect("watch playbook parse");
        assert!(matches!(
            cli.command,
            Some(Command::Watch {
                command: WatchCommand::Playbook { .. }
            })
        ));
    }

    #[test]
    fn parses_watch_add_and_alerts_triage() {
        let add = Cli::try_parse_from([
            "os-int",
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
        ])
        .expect("watch add");
        assert!(matches!(
            add.command,
            Some(Command::Watch {
                command: WatchCommand::Add { .. }
            })
        ));
        let both = Cli::try_parse_from([
            "os-int",
            "watch",
            "add",
            "--name",
            "bad",
            "--severity",
            "low",
            "--oql",
            "kind = domain",
            "--bridges",
        ]);
        assert!(both.is_err(), "conditions must be mutually exclusive");
        let triage = Cli::try_parse_from([
            "os-int",
            "alerts",
            "triage",
            "11111111-1111-4111-8111-111111111111",
            "--status",
            "acknowledged",
            "--note",
            "looking",
            "--case",
            "Case",
        ])
        .expect("alerts triage");
        assert!(matches!(
            triage.command,
            Some(Command::Alerts {
                command: AlertsCommand::Triage { .. }
            })
        ));
    }

    #[test]
    fn confirm_write_refuses_without_yes_when_stdin_is_not_a_tty() {
        let cli = Cli::try_parse_from(["os-int", "review", "accept", "Case", "X-1"]).expect("cli");
        assert!(!cli.yes);
        let error = confirm_write(&cli, "Accept AI item?").expect_err("non-tty");
        let text = error.to_string();
        assert!(text.contains("--yes"), "{text}");
        assert!(
            text.contains("not a TTY") || text.contains("Refusing"),
            "{text}"
        );
    }

    #[test]
    fn cli_review_accept_is_blocked_when_a_citation_is_missing() {
        let item = crate::app::review::ReviewItem {
            kind: crate::app::review::ReviewKind::Agent,
            proposal_id: Some(Uuid::new_v4()),
            run_id: None,
            merge: None,
            short_ref: Some("X-1".into()),
            title: "blocked".into(),
            group: "X-1 Q-1 · agent".into(),
            preview: Vec::new(),
            citations: vec![crate::app::review::ReviewCitation {
                reference: "S-99".into(),
                present: false,
                label: "missing".into(),
            }],
            rationale: String::new(),
            written_as: Some(crate::model::Provenance::Agent),
        };
        let error = review_write_guard(&item, true).expect_err("blocked");
        assert!(error.to_string().contains("missing source"), "{error}");
        assert!(item.matches_reference("X-1"));
        assert!(!item.matches_reference("X-10"));
    }

    #[test]
    fn cli_accept_copy_matches_item_provenance() {
        let ai = crate::app::review::ReviewItem {
            kind: crate::app::review::ReviewKind::Agent,
            proposal_id: Some(Uuid::new_v4()),
            run_id: None,
            merge: None,
            short_ref: Some("X-1".into()),
            title: "phish".into(),
            group: "X-1".into(),
            preview: Vec::new(),
            citations: Vec::new(),
            rationale: String::new(),
            written_as: Some(crate::model::Provenance::Agent),
        };
        assert!(review_confirm_prompt(&ai, true).contains("agent provenance"));
        assert!(review_accepted_copy(ai.written_as, true).contains('*'));
        assert!(review_accepted_copy(ai.written_as, false).contains('◆'));
        let analyst = crate::app::review::ReviewItem {
            written_as: Some(crate::model::Provenance::Analyst),
            ..ai
        };
        assert!(review_confirm_prompt(&analyst, true).contains("analyst provenance"));
        assert!(review_accepted_copy(analyst.written_as, false).contains("Analyst"));
    }

    #[test]
    fn json_flag_is_accepted_on_playbook_team_marking_cooccur_and_doctor() {
        for args in [
            ["os-int", "--json", "playbook", "list"].as_slice(),
            ["os-int", "--json", "team", "list", "Case"].as_slice(),
            ["os-int", "--json", "marking", "get", "Case"].as_slice(),
            ["os-int", "--json", "cooccur", "Case"].as_slice(),
            ["os-int", "--json", "doctor"].as_slice(),
        ] {
            let cli = Cli::try_parse_from(args).unwrap_or_else(|error| panic!("{args:?}: {error}"));
            assert!(cli.json, "{args:?}");
        }
    }

    #[test]
    fn glance_buckets_omit_zero_counts_and_skip_hollow_diamond_for_agent_findings() {
        let mut config = Config::default();
        config.ui.ascii = true;
        let env = crate::tui::TerminalEnv {
            no_color: true,
            ..crate::tui::TerminalEnv::default()
        };
        let theme = crate::tui::Theme::resolve(&config, &env);
        let counts = crate::app::case::GlanceCounts {
            total: 1,
            agent: 1,
            ..crate::app::case::GlanceCounts::default()
        };
        let text = format_glance_buckets(&counts, &theme);
        assert!(text.contains('*'), "{text}");
        assert!(!text.contains('◇'), "{text}");
        assert!(!text.contains('X'), "{text}");
        let cli = Cli::try_parse_from(["os-int", "--plain", "case", "Case"]).expect("plain");
        assert!(cli.plain);
        let theme = cli_theme(&cli);
        assert!(theme.glyphs.ascii);
        assert_eq!(theme.glyphs.external, "X");
        assert_eq!(theme.glyphs.ai, "*");
    }

    #[test]
    fn cooccur_window_rejects_values_that_would_panic() {
        let error = parse_cooccur_window(2_562_047_788_016).expect_err("must reject");
        assert!(error.to_string().contains("too large"), "{error}");
        let error = parse_cooccur_window(u64::MAX).expect_err("must reject");
        assert!(error.to_string().contains("too large"), "{error}");
        let ok = parse_cooccur_window(24).expect("default-sized window");
        assert_eq!(ok, chrono::Duration::hours(24));
    }

    #[test]
    fn json_flag_is_accepted_on_config() {
        let cli = Cli::try_parse_from(["os-int", "--json", "config"]).expect("config json");
        assert!(cli.json);
        assert!(matches!(cli.command, Some(Command::Config)));
    }

    #[test]
    fn jobs_plain_marks_use_ascii_status_symbols() {
        assert_eq!(JobStatus::Queued.symbol(true), "...");
        assert_eq!(JobStatus::Running.symbol(true), "*");
        assert_eq!(JobStatus::Succeeded.symbol(true), "ok");
        for status in [
            JobStatus::Queued,
            JobStatus::Running,
            JobStatus::Succeeded,
            JobStatus::Failed,
            JobStatus::Cancelled,
        ] {
            let mark = status.symbol(true);
            assert!(
                mark.bytes().all(|byte| byte.is_ascii()),
                "{status:?} {mark}"
            );
            assert!(
                !mark.contains('…') && !mark.contains('●') && !mark.contains('✓'),
                "{mark}"
            );
        }
    }

    #[test]
    fn resolve_suggest_merge_dry_run_and_entity_conflicts_cli() {
        let directory = tempfile::tempdir().expect("tempdir");
        let config = directory.path().join("config.toml");
        let data = directory.path().join("data");
        std::fs::create_dir_all(&data).expect("data dir");
        let database = data.join("os-int.sqlite3");
        let mut store = Store::open(&database).expect("store");
        let investigation = store
            .create_investigation("Conflict Case", "")
            .expect("case");
        let left = store
            .add_entity(
                investigation.id,
                EntityKind::Domain,
                "example.com",
                crate::model::Provenance::Collected,
                None,
            )
            .expect("left");
        let right = store
            .add_entity(
                investigation.id,
                EntityKind::Hostname,
                "example.com",
                crate::model::Provenance::External,
                None,
            )
            .expect("right");
        store
            .assert_property(
                investigation.id,
                crate::model::NewPropertyAssertion::new(
                    left,
                    "owner",
                    "Alice",
                    crate::model::Provenance::Collected,
                ),
            )
            .expect("left assert");
        store
            .assert_property(
                investigation.id,
                crate::model::NewPropertyAssertion::new(
                    right,
                    "owner",
                    "Bob",
                    crate::model::Provenance::External,
                ),
            )
            .expect("right assert");
        drop(store);

        let config_path = config.to_str().expect("utf-8");
        let data_path = data.to_str().expect("utf-8");
        let suggest = Cli::try_parse_from([
            "os-int",
            "--config",
            config_path,
            "--data-dir",
            data_path,
            "--json",
            "resolve",
            "suggest",
            "Conflict Case",
        ])
        .expect("suggest parse");
        resolve_command(
            &suggest,
            &ResolveCommand::Suggest {
                investigation: "Conflict Case".into(),
            },
        )
        .expect("suggest");

        let dry = Cli::try_parse_from([
            "os-int",
            "--config",
            config_path,
            "--data-dir",
            data_path,
            "--json",
            "resolve",
            "merge",
            "Conflict Case",
            "E-1",
            "E-2",
            "--dry-run",
        ])
        .expect("dry parse");
        resolve_command(
            &dry,
            &ResolveCommand::Merge {
                investigation: "Conflict Case".into(),
                entities: vec!["E-1".into(), "E-2".into()],
                reason: None,
                dry_run: true,
            },
        )
        .expect("dry-run");

        let merge = Cli::try_parse_from([
            "os-int",
            "--config",
            config_path,
            "--data-dir",
            data_path,
            "--yes",
            "--json",
            "resolve",
            "merge",
            "Conflict Case",
            "E-1",
            "E-2",
        ])
        .expect("merge parse");
        resolve_command(
            &merge,
            &ResolveCommand::Merge {
                investigation: "Conflict Case".into(),
                entities: vec!["E-1".into(), "E-2".into()],
                reason: Some("cli test".into()),
                dry_run: false,
            },
        )
        .expect("merge");

        let merges_cli = Cli::try_parse_from([
            "os-int",
            "--config",
            config_path,
            "--data-dir",
            data_path,
            "--json",
            "resolve",
            "merges",
            "Conflict Case",
        ])
        .expect("merges parse");
        resolve_command(
            &merges_cli,
            &ResolveCommand::Merges {
                investigation: "Conflict Case".into(),
            },
        )
        .expect("merges");
        let merge_id = {
            let store = Store::open(&database).expect("reopen");
            let case = store.require_investigation("Conflict Case").expect("case");
            let merges = store.list_entity_merges(case.id).expect("ledger");
            assert_eq!(merges.len(), 1);
            assert!(merges[0].is_active());
            merges[0].id.to_string()
        };

        let conflicts = Cli::try_parse_from([
            "os-int",
            "--config",
            config_path,
            "--data-dir",
            data_path,
            "--json",
            "entity",
            "conflicts",
            "Conflict Case",
            "E-1",
        ])
        .expect("conflicts parse");
        entity_command(
            &conflicts,
            &EntityCommand::Conflicts {
                investigation: "Conflict Case".into(),
                entity: "E-1".into(),
            },
        )
        .expect("conflicts");

        let store = Store::open(&database).expect("reopen");
        let post = store.entity_conflicts(left).expect("post conflicts");
        assert_eq!(post.len(), 1);
        assert_eq!(post[0].key, "owner");
        assert_eq!(post[0].assertions.len(), 2);
        drop(store);

        let unmerge = Cli::try_parse_from([
            "os-int",
            "--config",
            config_path,
            "--data-dir",
            data_path,
            "--yes",
            "--json",
            "resolve",
            "unmerge",
            "Conflict Case",
            &merge_id,
            "--reason",
            "cli undo",
        ])
        .expect("unmerge parse");
        resolve_command(
            &unmerge,
            &ResolveCommand::Unmerge {
                investigation: "Conflict Case".into(),
                merge_id,
                reason: Some("cli undo".into()),
            },
        )
        .expect("unmerge");
        let store = Store::open(&database).expect("reopen after unmerge");
        let case = store.require_investigation("Conflict Case").expect("case");
        let merges = store.list_entity_merges(case.id).expect("ledger");
        assert_eq!(merges.len(), 1);
        assert!(!merges[0].is_active());
        assert!(
            !store
                .load_investigation(case.id)
                .expect("load")
                .is_absorbed(right)
        );
    }
}
