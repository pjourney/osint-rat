/** Types matching JSON shapes from `src/api/mod.rs` and domain serde. */

export type Provenance =
  | "collected"
  | "external"
  | "analyst"
  | "analytical"
  | "agent";

export type Confidence =
  | "unknown"
  | "low"
  | "medium"
  | "high"
  | "confirmed";

export type Marking =
  | "unmarked"
  | "tlp:clear"
  | "tlp:green"
  | "tlp:amber"
  | "tlp:amber+strict"
  | "tlp:red";

export type SearchItemKind =
  | "entity"
  | "event"
  | "finding"
  | "hypothesis"
  | "note"
  | "source";

export interface Investigation {
  id: string;
  name: string;
  description: string;
  tags: string[];
  marking: Marking;
  created_at: string;
  updated_at: string;
}

export interface InvestigationSummary {
  investigation: Investigation;
  page_count: number;
  source_count: number;
  finding_count: number;
  entity_count: number;
}

export interface Entity {
  id: string;
  investigation_id: string;
  seq: number;
  kind: string | { other: string };
  value: string;
  label: string;
  notes: string;
  provenance: Provenance;
  /** Serde `Fields`: array of `[key, value]` pairs. */
  fields: Array<[string, string]> | Record<string, string>;
  source_ids: string[];
  created_at: string;
  updated_at: string;
}

export interface Relationship {
  id: string;
  investigation_id: string;
  seq: number;
  from_id: string;
  to_id: string;
  kind: string;
  provenance: Provenance;
  confidence: Confidence;
  notes: string;
  source_ids: string[];
  created_at: string;
  valid_from?: string | null;
  valid_to?: string | null;
}

export interface Source {
  id: string;
  investigation_id: string;
  seq: number;
  kind: string;
  title: string;
  url?: string | null;
  content_hash?: string | null;
  provenance: Provenance;
  created_at: string;
  admiralty?: string | null;
}

export interface Finding {
  id: string;
  investigation_id: string;
  seq: number;
  page_id?: string | null;
  title: string;
  details: string;
  confidence: Confidence;
  provenance: Provenance;
  source_ids: string[];
  marking: Marking;
  admiralty?: string | null;
  created_at: string;
  updated_at: string;
}

export interface CaseEvent {
  id: string;
  investigation_id: string;
  seq: number;
  title: string;
  description?: string;
  started_at?: string | null;
  ended_at?: string | null;
  provenance: Provenance;
  /** Serde `Fields`: array of `[key, value]` pairs (includes optional `marking`). */
  fields?: Array<[string, string]> | Record<string, string>;
  entity_ids?: string[];
  created_at: string;
}

export interface AuditEntry {
  id: string;
  investigation_id: string;
  seq: number;
  kind: string;
  actor: string;
  machine: string;
  occurred_at: string;
  summary: string;
  details?: Array<[string, string]> | Record<string, unknown>;
  target_ids: string[];
  prev_hash: string;
  hash: string;
}

export interface PropertyAssertion {
  id: string;
  investigation_id: string;
  entity_id: string;
  key: string;
  value: string;
  provenance: Provenance;
  confidence: Confidence;
  source_id?: string | null;
  asserted_by: string;
  asserted_at: string;
  superseded_at?: string | null;
  superseded_by?: string | null;
  valid_from?: string | null;
  valid_to?: string | null;
  admiralty?: string | null;
}

export interface ObjectSummary {
  id: string;
  reference: string;
  kind: string;
  value: string;
  label: string;
  provenance: string;
}

export interface SearchAroundNodeView {
  hop: number;
  id: string;
  reference: string;
  kind: string;
  value: string;
  label: string;
  provenance: string;
}

export interface SearchAroundEdgeView {
  id: string;
  kind: string;
  from_id: string;
  to_id: string;
  from_ref: string;
  to_ref: string;
  discovered_at_hop: number;
}

export interface SearchAroundView {
  hops_used: number;
  truncated: boolean;
  uncapped_node_count: number;
  uncapped_edge_count: number;
  nodes: SearchAroundNodeView[];
  edges: SearchAroundEdgeView[];
}

export interface SearchHit {
  kind: SearchItemKind;
  item_id: string;
  seq: number;
  short_ref: string;
  title: string;
  snippet: string;
  rank: number;
}

export interface SearchPage {
  query: string;
  match_query: string;
  hits: SearchHit[];
  next_cursor: string | null;
}

export interface GlobalSearchHit {
  investigation_id: string;
  investigation_name: string;
  investigation_marking: Marking;
  record_kind: SearchItemKind;
  record_id: string;
  title: string;
  snippet: string;
  provenance?: string | null;
  marking: Marking;
}

export interface GlobalSearchPage {
  query: string;
  match_query: string;
  hits: GlobalSearchHit[];
  total: number;
}

export interface AuditVerifyReport {
  investigation_id: string;
  name: string;
  valid: boolean;
  entry_count: number;
  head_hash: string | null;
  first_broken_index: number | null;
  error: string | null;
}

export interface UiBootstrap {
  /** Null when the server refuses to disclose the Bearer token (non-loopback). */
  token: string | null;
  bind: string;
  default_case: string | null;
  version: string;
}

export interface InvestigationsResponse {
  investigations: InvestigationSummary[];
}

export interface EntitiesResponse {
  entities: Entity[];
}

export interface RelationshipsResponse {
  relationships: Relationship[];
}

export interface SourcesResponse {
  sources: Source[];
}

export interface FindingsResponse {
  findings: Finding[];
}

export interface EventsResponse {
  events: CaseEvent[];
}

export interface AuditListResponse {
  audit: AuditEntry[];
}

export interface AssertionsResponse {
  assertions: PropertyAssertion[];
}

export type HypothesisStatus = "open" | "supported" | "refuted" | "archived";

export type EvidenceKind = "source" | "finding" | "entity" | "event" | "note";

export type EvidenceStance = "supports" | "refutes" | "neutral";

export type EvidenceWeight = "low" | "medium" | "high";

export interface Hypothesis {
  id: string;
  investigation_id: string;
  seq: number;
  title: string;
  statement: string;
  status: HypothesisStatus;
  marking: Marking;
  provenance: Provenance;
  created_at: string;
  updated_at: string;
}

export interface HypothesisEvidence {
  id: string;
  investigation_id: string;
  hypothesis_id: string;
  evidence_kind: EvidenceKind;
  evidence_id: string;
  stance: EvidenceStance;
  weight: EvidenceWeight;
  rationale: string;
  provenance: Provenance;
  created_at: string;
}

export interface AchHypothesisRow {
  hypothesis_id: string;
  seq: number;
  title: string;
  status: HypothesisStatus;
  supports_count: number;
  refutes_count: number;
  neutral_count: number;
  inconsistency_score: number;
  support_score: number;
  rank: number;
}

export interface AchEvidenceCell {
  hypothesis_id: string;
  stance: EvidenceStance;
  weight: EvidenceWeight;
}

export interface AchEvidenceRow {
  evidence_kind: EvidenceKind;
  evidence_id: string;
  diagnostic: boolean;
  diagnosticity_score: number;
  cells: AchEvidenceCell[];
}

export interface AchMatrix {
  hypotheses: AchHypothesisRow[];
  evidence: AchEvidenceRow[];
}

export interface HypothesesResponse {
  hypotheses: Hypothesis[];
}

export interface HypothesisEvidenceResponse {
  evidence: HypothesisEvidence[];
}

export interface OqlMatch {
  entity_id: string;
  kind: string;
  value: string;
  label: string;
  degree: number;
  created_at: string;
}

export interface OqlResponse {
  matches: OqlMatch[];
}

export interface SavedView {
  id: string;
  investigation_id: string;
  name: string;
  description?: string;
  query: string;
  default_max_marking?: Marking | null;
  created_at: string;
  updated_at: string;
}

export interface SavedViewsResponse {
  views: SavedView[];
}

export interface RunViewResponse {
  view: SavedView;
  matches: OqlMatch[];
}

export type ViewsStudioKind = "oql" | "graph_lens";

export type ViewsStudioValidationStatus = "ok" | "warning" | "error";

export interface ViewsStudioProvenanceMix {
  COL: number;
  EXT: number;
  ANL: number;
  AI: number;
}

export interface ViewsStudioKpis {
  total_saved_views: number;
  oql_query_views: number;
  graph_lens_views: number;
  total_evaluated_matches: number;
  views_with_errors: number;
  views_with_warnings: number;
  tlp_redacted_views: number;
  tlp_redacted_entities: number;
  tlp_redaction_total: number;
}

export interface ViewsStudioSampleMatch {
  entity_id: string;
  label: string;
  kind: string;
  provenance: string;
}

export interface SavedViewStudioRow {
  id: string;
  name: string;
  description: string;
  query: string;
  kind: ViewsStudioKind;
  marking?: Marking | null;
  default_max_marking?: Marking | null;
  tags: string[];
  created_at: string;
  updated_at: string;
  match_count: number;
  sample_matches: ViewsStudioSampleMatch[];
  provenance_mix: ViewsStudioProvenanceMix;
  validation_status: ViewsStudioValidationStatus;
  validation_message?: string | null;
  exceeds_max_marking: boolean;
}

export interface WorkbenchCaseSignals {
  entities: number;
  links: number;
  geo_entities: number;
  timeline_events: number;
  hypotheses: number;
  pending_proposals: number;
  watchlist_alerts: number;
  resolution_candidates: number;
}

export interface WorkbenchLayoutPreset {
  id: string;
  label: string;
  description: string;
  primary_view: string;
  secondary_view: string;
  default_split_ratio: number;
  recommended: boolean;
  reason: string;
}

export interface WorkbenchLayoutsView {
  case_id: string;
  case_name: string;
  effective_marking: Marking;
  max_marking?: Marking | null;
  as_of?: string | null;
  known_at?: string | null;
  presets: WorkbenchLayoutPreset[];
  case_signals: WorkbenchCaseSignals;
  passive_only: boolean;
  zero_writeback: boolean;
  tlp_enforced: boolean;
}

export interface ViewsStudioView {
  investigation_id: string;
  max_marking?: Marking | null;
  kpis: ViewsStudioKpis;
  views: SavedViewStudioRow[];
  redaction_counts: {
    entities: number;
    relationships: number;
    sources: number;
    findings: number;
  };
  safety: {
    passive_only: boolean;
    zero_writeback: boolean;
    tlp_enforced: boolean;
  };
  passive_only: boolean;
  zero_writeback: boolean;
  tlp_enforced: boolean;
}

export interface ViewsStudioPreviewMatch {
  entity_id: string;
  reference: string;
  kind: string;
  value: string;
  label: string;
  degree: number;
  provenance: string;
  marking: Marking;
  admiralty?: string | null;
  created_at: string;
}

export interface ViewsStudioPreviewRelationship {
  id: string;
  from_id: string;
  to_id: string;
  kind: string;
  provenance: string;
}

export interface ViewsStudioPreview {
  view: SavedView;
  kind: ViewsStudioKind;
  matches: ViewsStudioPreviewMatch[];
  relationships: ViewsStudioPreviewRelationship[];
  match_count: number;
  provenance_mix: ViewsStudioProvenanceMix;
  validation_status: ViewsStudioValidationStatus;
  validation_message?: string | null;
  max_marking?: Marking | null;
  as_of?: string | null;
  redaction_counts: {
    entities: number;
    relationships: number;
  };
  exceeds_max_marking: boolean;
  passive_only: boolean;
  zero_writeback: boolean;
  tlp_enforced: boolean;
}

export type TimelineTrack =
  | "observation"
  | "assertion"
  | "relationship"
  | "snapshot"
  | "watch_trigger"
  | "audit";

export type TimelineAxis = "recorded" | "valid";

export type TimelineOrder = "desc" | "asc";

export type TimelineTimestampKind = "recorded" | "valid";

export type TimelineProvenanceBadge = "COL" | "EXT" | "ANL" | "AI";

export interface CaseTimelineEvent {
  id: string;
  track: TimelineTrack;
  timestamp: string;
  recorded_at: string;
  valid_from?: string | null;
  valid_to?: string | null;
  timestamp_kind: TimelineTimestampKind;
  title: string;
  summary: string;
  provenance?: string | null;
  marking: string;
  entity_ids: string[];
  source_id?: string | null;
  metadata: Record<string, string>;
}

export interface TimelineTrackCounts {
  observation: number;
  assertion: number;
  relationship: number;
  snapshot: number;
  watch_trigger: number;
  audit: number;
}

export interface TimelineHistogramBucket {
  start: string;
  end: string;
  label: string;
  count: number;
  track_counts: TimelineTrackCounts;
}

export interface CaseTimelineReport {
  events: CaseTimelineEvent[];
  total_matching: number;
  truncated: boolean;
  limit: number;
  axis: TimelineAxis;
  order: TimelineOrder;
  track_counts: TimelineTrackCounts;
  buckets: TimelineHistogramBucket[];
}

export interface ActiveSpan {
  first: string;
  last: string;
  total_observations: number;
  active_days: number;
}

export interface QuietGap {
  start: string;
  end: string;
  duration_secs: number;
}

export interface BurstWindow {
  bucket_start: string;
  bucket_end: string;
  count: number;
  baseline_mean: number;
  z_score: number;
  entity_ids: string[];
}

export interface PatternOfLifeReport {
  entity_id: string | null;
  tz_offset_minutes: number;
  observation_count: number;
  hour_of_day: number[];
  day_of_week: number[];
  hour_of_week: number[][];
  peak_hours: number[];
  peak_days: number[];
  active_span: ActiveSpan | null;
  cadence_entropy_bits: number;
  quiet_gaps: QuietGap[];
  bursts: BurstWindow[];
  analytical_lead_only: true;
}

export interface CoOccurrencePair {
  entity_a: string;
  entity_b: string;
  co_occurrence_count: number;
  entity_a_count: number;
  entity_b_count: number;
  jaccard: number;
  first_co_occurrence: string;
  last_co_occurrence: string;
  min_delta_secs: number;
  sample_timestamps: string[];
}

export interface CoOccurrenceReport {
  window_secs: number;
  min_co_occurrences: number;
  pair_count: number;
  pairs: CoOccurrencePair[];
  analytical_lead_only: true;
  never_auto_link: true;
  never_writes_store: true;
}

export interface PivotOccurrence {
  investigation_id: string;
  investigation_name: string;
  entity_id: string;
  entity_seq: number;
  entity_value: string;
  entity_label: string;
}

export interface PivotCluster {
  kind: string;
  normalized_value: string;
  case_count: number;
  occurrences: PivotOccurrence[];
}

export interface PivotReport {
  min_cases: number;
  shared_keys: number;
  clusters: PivotCluster[];
}

export interface PivotLookupReport {
  value: string;
  kind: string | null;
  case_count: number;
  occurrences: PivotOccurrence[];
}

export interface PivotMatrixCase {
  id: string;
  name: string;
  marking: Marking;
  entity_count: number;
  bridge_count: number;
}

export interface PivotMatrixPair {
  case_a_id: string;
  case_b_id: string;
  shared_count: number;
  sample_keys: string[];
}

export interface PivotMatrixOccurrence {
  investigation_id: string;
  investigation_name: string;
  investigation_marking: Marking;
  entity_id: string;
  short_ref: string;
  entity_marking: Marking;
  provenance: Provenance;
}

export interface PivotMatrixBridge {
  kind: string;
  canonical_key: string;
  display_label: string;
  case_count: number;
  highest_marking: Marking;
  occurrences: PivotMatrixOccurrence[];
}

export interface PivotMatrixReport {
  cases: PivotMatrixCase[];
  pairs: PivotMatrixPair[];
  bridges: PivotMatrixBridge[];
}

export type CorroborationStatus =
  | "corroborated"
  | "single_origin_echo"
  | "uncorroborated";

export interface CorroborationClaim {
  kind: "assertion" | "finding";
  claim_key: string;
  entity_id: string | null;
  assertion_ids: string[];
  finding_ids: string[];
  source_ids: string[];
  origins: string[];
  distinct_sources: number;
  distinct_origins: number;
  status: CorroborationStatus;
  strongest_admiralty?: string | null;
  circular_warnings: string[];
}

export interface CorroborationReport {
  claims: CorroborationClaim[];
  corroborated: number;
  single_origin_echo: number;
  uncorroborated: number;
  circular_warning_count: number;
}

export type PlaybookStepSafety = "ok" | "refused";

export type PlaybookStepMode = "passive" | "active";

export interface PlaybookCatalogStep {
  index: number;
  kind: string;
  collector_or_tool?: string | null;
  mode: PlaybookStepMode | string;
  expected_provenance?: string | null;
  required_inputs: string[];
  requires_network: boolean;
  safety: PlaybookStepSafety | string;
  blocked_reason?: string | null;
  detail: string;
}

export interface PlaybookCatalogEntry {
  id: string;
  name: string;
  description: string;
  target_kinds: string[];
  steps: PlaybookCatalogStep[];
  passive_only: boolean;
  origin: string;
  step_count: number;
  executable: boolean;
  blocked_reason?: string | null;
}

export interface PlaybookCatalog {
  playbooks: PlaybookCatalogEntry[];
  passive_only: true;
}

export interface CollectorStudioSafety {
  passive_only: true;
  active_tools_refused: true;
  no_shell_execution: true;
  zero_writeback: true;
  provenance_enforced: "collected" | string;
}

export interface CollectorStudioKpis {
  builtin_passive_collector_count: number;
  supported_entity_kinds_count: number;
  custom_sidecar_count: number;
  custom_sidecar_admitted: number;
  custom_sidecar_refused: number;
  case_snapshot_count?: number | null;
}

export interface CollectorRegistryRow {
  id: string;
  name: string;
  source_tier: "built_in" | "custom_sidecar" | string;
  mode: "passive" | "active_refused" | string;
  admitted: boolean;
  refusal_reason?: string | null;
  supported_entity_kinds: string[];
  provenance: "COL" | string;
  description: string;
  rate_limit_hint?: string | null;
  requires_api_key: boolean;
  offline_safe: boolean;
  snapshot_count?: number | null;
  latest_captured_at?: string | null;
}

export interface CollectorCompatibilityRow {
  entity_kind: string;
  collector_ids: string[];
}

export interface CollectorStudioView {
  safety: CollectorStudioSafety;
  kpis: CollectorStudioKpis;
  collectors: CollectorRegistryRow[];
  compatibility: CollectorCompatibilityRow[];
  investigation_id?: string | null;
  max_marking?: Marking | string | null;
}

export interface SidecarManifestSummary {
  tool_name: string;
  mode: string;
  supported_entity_kinds: string[];
}

export interface SidecarManifestValidationReport {
  valid: boolean;
  admitted: boolean;
  passive_compliant: boolean;
  zero_execution: true;
  zero_writeback: true;
  refusal_reasons: string[];
  warnings: string[];
  parsed?: SidecarManifestSummary | null;
}

export interface PlaybookPlanEntity {
  id: string;
  short_ref: string;
  kind: string;
  value: string;
  label: string;
}

export interface PlaybookSkipReason {
  entity_id?: string | null;
  short_ref?: string | null;
  value?: string | null;
  reason: string;
}

export interface PlaybookPassiveSafety {
  ok: boolean;
  passive_only: boolean;
  blocked_reason?: string | null;
  checked_steps: number;
  refused_steps: number;
}

export interface PlaybookPlanStep {
  index: number;
  kind: string;
  collector_or_tool?: string | null;
  mode: PlaybookStepMode | string;
  expected_provenance?: string | null;
  requires_network: boolean;
  safety: PlaybookStepSafety | string;
  blocked_reason?: string | null;
  matched_entities: PlaybookPlanEntity[];
  skipped: PlaybookSkipReason[];
  detail: string;
}

export interface PlaybookPlanReport {
  playbook_id: string;
  playbook_name: string;
  target_kinds: string[];
  passive_only: boolean;
  zero_writeback: boolean;
  estimated_step_count: number;
  selected_entity_count: number;
  matched_entity_count: number;
  passive_safety: PlaybookPassiveSafety;
  steps: PlaybookPlanStep[];
  skipped_entities: PlaybookSkipReason[];
  warnings: string[];
  max_marking?: string | null;
  as_of?: string | null;
  known_at?: string | null;
}

export interface PlaybookRunHistoryItem {
  id: string;
  kind: string;
  playbook_id: string;
  playbook_name: string;
  seed_kind: string;
  seed_value: string;
  target_entity_ids: string[];
  dry_run: boolean;
  automation: boolean;
  status: string;
  summary: string;
  error?: string | null;
  provenance: string;
  created_at: string;
  finished_at?: string | null;
}

export interface PlaybookCollectionHistory {
  playbook_runs: PlaybookRunHistoryItem[];
  collector_snapshots: CollectorSnapshot[];
}

export interface PlaybookRunReport {
  dry_run: boolean;
  executed: boolean;
  passive_safety: PlaybookPassiveSafety;
  plan: PlaybookPlanReport;
  message?: string | null;
}

export type AppView =
  | "workspace"
  | "mission"
  | "ontology"
  | "timeline"
  | "graph"
  | "map"
  | "triad"
  | "ach"
  | "oql"
  | "intel"
  | "dossier"
  | "briefing"
  | "snapshots"
  | "playbooks"
  | "governance"
  | "proposals"
  | "resolution"
  | "audit"
  | "stix"
  | "cases"
  | "views"
  | "collectors"
  | "portfolio"
  | "notebook"
  | "lineage"
  | "queryBuilder"
  | "dossier360"
  | "pathfinding"
  | "compare"
  | "temporalReplay"
  | "health"
  | "bulkTriage"
  | "relationships"
  | "evidenceVault"
  | "assertionConflicts"
  | "releaseReadiness"
  | "caseCompare"
  | "achSensitivity"
  | "egoNetwork"
  | "temporalAnomalies"
  | "identifierCorrelation"
  | "blindspotAnalysis"
  | "blueprints"
  | "auditChain";

export type PortfolioSortKey = "risk" | "entities" | "alerts" | "proposals" | "name";

export type PortfolioPressureBand = "nominal" | "elevated" | "critical";

export interface PortfolioProvenanceMix {
  collected: number;
  extracted: number;
  analyst: number;
  ai: number;
}

export interface PortfolioCaseRow {
  case_id: string;
  case_name: string;
  marking: string;
  updated_at: string;
  entities: number;
  links: number;
  evidence: number;
  hypotheses: number;
  pending_proposals: number;
  active_alerts: number;
  resolution_candidates: number;
  provenance_mix: PortfolioProvenanceMix;
  audit_chain_ok: boolean;
  audit_entry_count: number;
  pressure_score: number;
  pressure_band: PortfolioPressureBand | string;
}

export interface PortfolioOverlapCell {
  case_a_id: string;
  case_b_id: string;
  shared_entity_count: number;
  jaccard_score: number;
  top_shared_kinds: string[];
}

export interface PortfolioSharedHotspot {
  kind: string;
  value: string;
  case_count: number;
  case_ids: string[];
}

export interface PortfolioTlpBucket {
  marking: string;
  case_count: number;
  entity_count: number;
}

export interface PortfolioTotals {
  visible_cases: number;
  total_entities: number;
  total_links: number;
  total_evidence: number;
  total_pending_proposals: number;
  total_active_alerts: number;
  total_resolution_candidates: number;
  shared_entity_bridges: number;
  audit_chains_valid: number;
  audit_chains_broken: number;
}

export interface PortfolioMatrixView {
  effective_marking: string | null;
  redacted_case_count: number;
  totals: PortfolioTotals;
  tlp_distribution: PortfolioTlpBucket[];
  cases: PortfolioCaseRow[];
  overlap_matrix: PortfolioOverlapCell[];
  shared_hotspots: PortfolioSharedHotspot[];
}

export interface OperationsKpis {
  visible_case_count: number;
  excluded_case_count: number;
  total_entities: number;
  total_relationships: number;
  total_pending_proposals: number;
  total_open_conflicts: number;
  total_triggered_watches: number;
  total_schema_violations: number;
  verified_audit_chain_count: number;
}

export interface AuditChainHealth {
  verified_case_count: number;
  broken_case_count: number;
  total_audit_entries: number;
}

export interface CaseOperationalSummary {
  investigation_id: string;
  name: string;
  description: string;
  marking: Marking;
  updated_at: string;
  entity_count: number;
  relationship_count: number;
  evidence_count: number;
  finding_count: number;
  pending_proposal_count: number;
  open_conflict_count: number;
  active_watch_count: number;
  triggered_watch_count: number;
  schema_has_custom: boolean;
  schema_violation_count: number;
  active_merge_count: number;
  audit_entry_count: number;
  audit_chain_valid: boolean;
  latest_activity_at: string | null;
}

export interface RecentAuditActivityItem {
  investigation_id: string;
  investigation_name: string;
  investigation_marking: Marking;
  action: string;
  actor: string;
  timestamp: string;
  summary: string;
  audit_seq: number;
}

export interface OperationsOverviewView {
  ceiling: Marking | null;
  kpis: OperationsKpis;
  audit_chain_health: AuditChainHealth;
  cases: CaseOperationalSummary[];
  recent_activity: RecentAuditActivityItem[];
}

export type ProposalStatus = "pending" | "accepted" | "rejected" | "invalid";

export type AgentAction =
  | {
      action: "ADD_FINDING";
      title: string;
      details?: string;
      confidence?: string | null;
      sources?: string[];
    }
  | { action: "ADD_NOTE"; body: string }
  | {
      action: "CREATE_PAGE";
      title: string;
      page_type?: string | null;
      target?: string | null;
      description?: string | null;
    }
  | {
      action: "LINK_ENTITY";
      from: string;
      to: string;
      relation: string;
      sources?: string[];
    }
  | { action: "RUN_COLLECTOR"; collector: string; target: string }
  | { action: "GENERATE_REPORT"; format?: string | null }
  | {
      action: "PROPOSE_RESOLVE";
      entities: string[];
      reason?: string;
    }
  | {
      action: "PROPOSE_UNRESOLVE";
      entity: string;
      reason?: string;
    }
  | { action: "RUN_PLAYBOOK"; playbook: string }
  | {
      action: "ASSERT_FINDING_TEMPLATE";
      title: string;
      details?: string;
    }
  | {
      action: "PROPOSE_HYPOTHESIS";
      title: string;
      statement?: string;
    };

export interface Proposal {
  id: string;
  investigation_id: string;
  agent_run_id: string;
  seq: number;
  action: AgentAction;
  status: ProposalStatus;
  error?: string | null;
  created_at: string;
  decided_at?: string | null;
  decided_by?: string | null;
}

export type ProposalStudioKind =
  | "finding"
  | "relationship"
  | "entity"
  | "hypothesis"
  | "note"
  | "page"
  | "job"
  | "property_assertion";

export type ProposalStudioStatusFilter = "pending" | "approved" | "rejected" | "all";

export interface ProposalDiffField {
  field: string;
  value: string;
  change: string;
}

export interface ProposalDiffPreview {
  summary: string;
  before: ProposalDiffField[];
  after: ProposalDiffField[];
  writes_on_approve: boolean;
}

export interface ProposalEvidenceRef {
  kind: string;
  id: string;
  reference: string;
  label: string;
  marking: Marking;
}

export interface ProposalStudioCard {
  id: string;
  short_ref: string;
  kind: ProposalStudioKind;
  action: string;
  status: ProposalStatus;
  studio_status: string;
  provenance_badge: string;
  provenance: Provenance;
  confidence: number;
  confidence_label: string;
  marking: Marking;
  created_at: string;
  decided_at?: string | null;
  decided_by?: string | null;
  rationale?: string | null;
  summary: string;
  diff: ProposalDiffPreview;
  evidence: ProposalEvidenceRef[];
  target_entity_ids: string[];
  error?: string | null;
}

export interface ProposalStudioKpis {
  pending: number;
  approved: number;
  rejected: number;
  invalid: number;
  by_kind: Record<string, number>;
  average_confidence: number;
  redacted_count: number;
  zero_silent_writeback: boolean;
  ai_never_relabelled_col: boolean;
}

export interface ProposalStudioAuditRow {
  proposal_id: string;
  short_ref: string;
  status: ProposalStatus;
  studio_status: string;
  decided_at?: string | null;
  decided_by?: string | null;
  rationale?: string | null;
  summary: string;
  before_status: string;
  after_status: string;
}

export interface ProposalStudioView {
  investigation_id: string;
  max_marking?: Marking | null;
  kpis: ProposalStudioKpis;
  proposals: ProposalStudioCard[];
  audit: ProposalStudioAuditRow[];
}

export interface BatchDecideOutcome {
  proposal_id: string;
  status: "succeeded" | "skipped" | "failed";
  proposal_status?: ProposalStatus | null;
  error?: string | null;
}

export interface BatchDecideReport {
  decision: string;
  confirm: boolean;
  succeeded: number;
  skipped: number;
  failed: number;
  outcomes: BatchDecideOutcome[];
}

export type TimelineRecordType = "event" | "finding" | "source";

export type ProvenanceBadgeCode = "COL" | "EXT" | "ANL" | "AI";

export interface TimelineItem {
  id: string;
  recordType: TimelineRecordType;
  timestamp: string;
  title: string;
  summary: string;
  provenance: Provenance;
  entityIds: string[];
  sourceId?: string;
  findingId?: string;
  eventId?: string;
}

export type PathDirection = "undirected" | "directed";

export type TemporalAxis = "valid_time" | "transaction_time";

/** Query tokens accepted by `/graph/diff?axis=` (also `known` → transaction_time). */
export type TemporalAxisQuery = TemporalAxis | "valid" | "known" | "transaction";

export interface GraphAsOfView {
  valid_at: string;
  known_at?: string | null;
  entities: Entity[];
  relationships: Relationship[];
  entity_count: number;
  relationship_count: number;
}

export type GraphWorkbenchAxis = "valid" | "recorded";

export interface GraphWorkbenchNode {
  id: string;
  reference: string;
  kind: string;
  value: string;
  label: string;
  provenance: Provenance;
  marking: Marking;
  hop?: number | null;
  community_id?: number | null;
  centrality_score: number;
  pagerank: number;
  degree: number;
  is_articulation_point: boolean;
  admiralty?: string | null;
}

export interface GraphWorkbenchEdge {
  id: string;
  reference: string;
  kind: string;
  from_id: string;
  to_id: string;
  from_ref: string;
  to_ref: string;
  provenance: Provenance;
  confidence: Confidence;
  is_bridge: boolean;
  on_shortest_path: boolean;
}

export interface GraphWorkbenchView {
  nodes: GraphWorkbenchNode[];
  edges: GraphWorkbenchEdge[];
  node_count: number;
  edge_count: number;
  seed_id?: string | null;
  hops_used?: number | null;
  truncated: boolean;
  provenance: {
    collected: number;
    external: number;
    analyst: number;
    analytical: number;
    agent: number;
  };
  provenance_badges: Record<string, number>;
  redaction: {
    max_marking?: Marking | null;
    entities: number;
    relationships: number;
    total_redacted: number;
  };
  shortest_path?: {
    found: boolean;
    hops: number;
    node_ids: string[];
    edge_ids: string[];
  } | null;
  communities: Array<{ id: number; member_ids: string[]; size: number }>;
  articulation_ids: string[];
  bridge_ids: string[];
  max_marking?: Marking | null;
  as_of?: string | null;
  known_at?: string | null;
  axis?: GraphWorkbenchAxis | null;
  passive_only: boolean;
  zero_writeback: boolean;
}

export interface GraphAsOfSnapshot {
  entities: Entity[];
  relationships: Relationship[];
}

export interface GraphTemporalDiffView {
  from: string;
  to: string;
  axis: TemporalAxis;
  known_at?: string | null;
  added_entities: string[];
  removed_entities: string[];
  added_relationships: string[];
  removed_relationships: string[];
  unchanged_entities: number;
  unchanged_relationships: number;
  added_assertions: string[];
  removed_assertions: string[];
  changed_properties: Array<{ entity_id: string; key: string }>;
  from_snapshot: GraphAsOfSnapshot;
  to_snapshot: GraphAsOfSnapshot;
}

export interface PathStep {
  from_id: string;
  to_id: string;
  relationship_id: string;
  relationship_kind: string;
  confidence: Confidence;
  provenance: Provenance;
  reversed: boolean;
}

export interface GraphPath {
  hops: number;
  entity_ids: string[];
  steps: PathStep[];
}

export interface ShortestPathsReport {
  from_id: string;
  to_id: string;
  direction: PathDirection;
  max_hops: number;
  paths: GraphPath[];
}

export interface BridgeEdge {
  relationship_id: string;
  from_id: string;
  to_id: string;
  relationship_kind: string;
  split_sizes: [number, number];
}

export interface ArticulationPoint {
  entity_id: string;
  kind: string;
  value: string;
  degree: number;
  components_created: number;
}

export interface BridgesReport {
  bridges: BridgeEdge[];
  articulation_points: ArticulationPoint[];
}

export interface PredictedLink {
  from_id: string;
  to_id: string;
  from_label: string;
  to_label: string;
  from_kind: string;
  to_kind: string;
  adamic_adar: number;
  jaccard: number;
  common_neighbors: number;
  preferential_attachment: number;
  shared_neighbor_ids: string[];
  shared_neighbor_labels: string[];
  provenance: "ANL";
  rationale: string;
}

export interface LinkPredictionReport {
  predictions: PredictedLink[];
  entity_id: string | null;
  min_common_neighbors: number;
  limit: number;
  rank_by: "adamic_adar" | "jaccard" | "common_neighbors";
  candidate_count: number;
  analytical_lead_only: true;
  never_auto_link: true;
  never_writes_store: true;
}

export interface EntityCentralityView {
  entity_id: string;
  reference: string;
  kind: string;
  value: string;
  label: string;
  degree: number;
  pagerank: number;
  betweenness: number;
  core_number: number;
}

export interface CentralityReport {
  entities: EntityCentralityView[];
  entity_count: number;
  edge_count: number;
  max_core: number;
  iterations: number;
  converged: boolean;
}

export interface CommunityMemberView {
  entity_id: string;
  reference: string;
  kind: string;
  value: string;
  label: string;
}

export interface CommunityView {
  id: number;
  members: CommunityMemberView[];
  internal_edges: number;
  external_edges: number;
  conductance: number;
}

export interface CommunityReport {
  communities: CommunityView[];
  modularity: number;
  entity_count: number;
  edge_count: number;
  converged: boolean;
}

export interface EntityRefView {
  entity_id: string;
  reference: string;
  kind: string;
  value: string;
  label: string;
}

export interface TriangleMotifView {
  entity_ids: [string, string, string] | string[];
  entities: EntityRefView[];
  relationship_ids: string[];
  relationship_kinds: string[];
}

export interface StarMotifView {
  hub: EntityRefView;
  degree: number;
  spoke_ids: string[];
  spokes: EntityRefView[];
  spoke_kind_counts: Record<string, number>;
}

export interface SharedPivotMotifView {
  left: EntityRefView;
  right: EntityRefView;
  shared_pivot_count: number;
  shared_pivot_ids: string[];
  shared_pivots: EntityRefView[];
  shared_pivot_kinds: string[];
}

export interface MotifsReport {
  triangles: TriangleMotifView[];
  stars: StarMotifView[];
  shared_pivots: SharedPivotMotifView[];
  truncated: boolean;
  max_motifs: number;
  min_star_degree: number;
  min_shared_pivots: number;
  max_marking?: Marking | null;
}

export interface CycleMatchView {
  entity_ids: string[];
  entities: EntityRefView[];
  relationship_ids: string[];
  length: number;
  directed: boolean;
}

export interface CyclesReport {
  cycles: CycleMatchView[];
  truncated: boolean;
  directed: boolean;
  max_cycle_len: number;
  max_cycles: number;
  max_marking?: Marking | null;
}

export interface EgoAssertionChange {
  entity_id: string;
  property_key: string;
  before_values: string[];
  after_values: string[];
}

export interface EgoDiffCounts {
  added_entities: number;
  removed_entities: number;
  retained_entities: number;
  added_relationships: number;
  removed_relationships: number;
  retained_relationships: number;
  changed_assertions: number;
}

export interface EgoDiffReport {
  seed: EntityRefView;
  depth: number;
  axis: TemporalAxis;
  from: string;
  to: string;
  added_entities: EntityRefView[];
  removed_entities: EntityRefView[];
  retained_entity_count: number;
  added_relationships: string[];
  removed_relationships: string[];
  retained_relationship_count: number;
  changed_assertions: EgoAssertionChange[];
  counts: EgoDiffCounts;
  max_marking?: Marking | null;
}

/* —— Governance: watches, alerts, resolution, schema, release —— */

export type WatchSeverity = "info" | "low" | "medium" | "high" | "critical";

export type AlertStatus = "open" | "acknowledged" | "dismissed" | "resolved";

export type WatchCondition =
  | { type: "oql_match_count"; query: string; min_matches: number }
  | { type: "schema_violation"; min_violations: number }
  | { type: "bridge_detected"; min_bridges: number }
  | {
      type: "cycle_detected";
      directed: boolean;
      max_cycle_len: number;
      min_cycles: number;
    }
  | { type: "cross_case_pivot"; min_overlaps: number };

export type WatchConditionKind = WatchCondition["type"];

export interface WatchRule {
  id: string;
  investigation_id: string;
  name: string;
  severity: WatchSeverity;
  condition: WatchCondition;
  enabled: boolean;
  max_marking?: Marking | null;
  created_at: string;
  updated_at: string;
}

export interface Alert {
  id: string;
  investigation_id: string;
  rule_id: string;
  rule_name: string;
  severity: WatchSeverity;
  status: AlertStatus;
  provenance: Provenance;
  fingerprint: string;
  title: string;
  summary: string;
  matched_entity_ids: string[];
  created_at: string;
  updated_at: string;
  triaged_at?: string | null;
  triage_note?: string | null;
}

export interface WatchEvaluationReport {
  evaluated_rules: number;
  triggered_rules: number;
  created_alerts: number;
  deduped_alerts: number;
  auto_resolved_alerts: number;
  alerts: Alert[];
}

export type MatchEvidence =
  | {
      type: "canonical_value_match";
      kind: string;
      canonical: string;
      left_value: string;
      right_value: string;
    }
  | {
      type: "username_profile_url";
      username: string;
      profile_url: string;
      handle: string;
    }
  | {
      type: "normalized_name";
      entity_kind: string;
      normalized: string;
      left_value: string;
      right_value: string;
    }
  | {
      type: "shared_identifier";
      key: string;
      canonical: string;
      left_value: string;
      right_value: string;
    }
  | {
      type: "shared_neighbors";
      shared_count: number;
      neighbor_ids: string[];
      sample_neighbors: string[];
    };

export interface ConflictingAssertion {
  assertion_id: string;
  entity_id: string;
  value: string;
  provenance: Provenance;
  confidence: Confidence;
  source_id?: string | null;
  asserted_at: string;
}

export interface PropertyConflict {
  key: string;
  assertions: ConflictingAssertion[];
}

/** Additive Object Explorer fields on `GET …/objects/{reference}` (flattened with ObjectView). */
export interface PropertyAssertionExplorerEntry {
  id: string;
  key: string;
  value: string;
  /** Compact badge: COL / EXT / ANL / AI. */
  provenance: string;
  provenance_key: string;
  source_id?: string | null;
  asserted_at: string;
  observed_at?: string | null;
  valid_from?: string | null;
  valid_to?: string | null;
  superseded_at?: string | null;
  is_active: boolean;
  admiralty?: string | null;
}

export interface PropertyAssertionGroupView {
  key: string;
  has_conflict: boolean;
  assertions: PropertyAssertionExplorerEntry[];
}

export interface EntityAdmiraltySourceGrade {
  source_id: string;
  reference: string;
  title: string;
  grade?: string | null;
}

export interface EntityAdmiraltySummary {
  sources: EntityAdmiraltySourceGrade[];
  strongest?: string | null;
}

export interface EntityCorroborationSummary {
  corroborated: number;
  single_origin_echo: number;
  uncorroborated: number;
  circular_warning_count: number;
  claims: CorroborationClaim[];
}

export interface ObjectExplorerPivotSummary {
  value: string;
  kind?: string | null;
  case_count: number;
  other_case_count: number;
  other_match_count: number;
  has_cross_case_matches: boolean;
}

export interface ObjectExplorerEvent {
  id: string;
  reference: string;
  title: string;
  started_at: string;
  provenance: string;
}

export interface ObjectSourceView {
  reference: string;
  title: string;
  provenance: string;
}

export interface ObjectFindingView {
  reference: string;
  title: string;
  provenance: string;
}

/** Enriched Object Explorer panel (`ObjectView` fields flattened at top level). */
export interface ObjectExplorerView {
  object_type: string;
  object_label: string;
  title: string;
  short_ref: string;
  groups: Array<{
    id: string;
    label: string;
    properties: Array<{ key: string; label: string; value: string; required: boolean }>;
  }>;
  links: Array<{
    label: string;
    catalogued: boolean;
    links: Array<{
      direction: string;
      relationship_kind: string;
      entity_ref: string;
      entity_label: string;
      entity_kind: string;
    }>;
  }>;
  sources: ObjectSourceView[];
  findings: ObjectFindingView[];
  constituents: Array<{
    reference: string;
    kind: string;
    value: string;
    label: string;
  }>;
  resolution_ref?: string | null;
  entity_id?: string | null;
  property_assertions: PropertyAssertionGroupView[];
  conflicts: PropertyConflict[];
  admiralty: EntityAdmiraltySummary;
  corroboration: EntityCorroborationSummary;
  pivot: ObjectExplorerPivotSummary;
  events: ObjectExplorerEvent[];
}

export interface ResolutionSuggestionView {
  score: number;
  rule: string;
  reason: string;
  evidence: MatchEvidence[];
  conflicts: PropertyConflict[];
  entities: ObjectSummary[];
}

export interface PropertyWrite {
  key: string;
  previous?: string | null;
  new_value: string;
}

export type ResolutionStatus = "active" | "unresolved";

export interface Resolution {
  id: string;
  investigation_id: string;
  seq: number;
  canonical_id: string;
  constituent_ids: string[];
  status: ResolutionStatus;
  reason: string;
  created_by: string;
  created_at: string;
  unresolved_by?: string | null;
  unresolved_at?: string | null;
  property_writes: PropertyWrite[];
  source_writes: string[];
}

export interface ResolutionRejection {
  investigation_id: string;
  entity_a: string;
  entity_b: string;
  reason?: string | null;
  created_at: string;
}

export interface ResolutionStudioKpis {
  candidate_pair_count: number;
  high_confidence_pair_count: number;
  not_same_rejection_count: number;
  active_merge_ledger_count: number;
  property_conflict_count: number;
  never_auto_merge: boolean;
  reversible_v17_ledger: boolean;
}

export interface ResolutionStudioField {
  key: string;
  value: string;
}

export interface ResolutionStudioEntitySnapshot {
  id: string;
  short_ref: string;
  kind: string;
  value: string;
  label: string;
  marking: Marking;
  provenance: Provenance;
  provenance_badge: string;
  identifier_summary: ResolutionStudioField[];
  neighbor_count: number;
}

export interface ResolutionStudioSharedIdentifier {
  key: string;
  canonical: string;
  left_value: string;
  right_value: string;
}

export interface ResolutionStudioSharedNeighbors {
  shared_count: number;
  neighbor_ids: string[];
  sample_neighbors: string[];
}

export interface ResolutionStudioFieldDelta {
  key: string;
  left_value?: string | null;
  right_value?: string | null;
}

export interface ResolutionStudioScoreBreakdown {
  shared_identifiers: ResolutionStudioSharedIdentifier[];
  name_similarity: number;
  shared_neighbors: ResolutionStudioSharedNeighbors;
  field_matches: ResolutionStudioFieldDelta[];
  field_conflicts: ResolutionStudioFieldDelta[];
}

export interface ResolutionStudioEdgePreview {
  relationship_id: string;
  kind: string;
  from_id: string;
  to_id: string;
  from_label: string;
  to_label: string;
}

export interface ResolutionStudioMergePreview {
  consolidating_fields: ResolutionStudioFieldDelta[];
  conflicting_fields: ResolutionStudioFieldDelta[];
  consolidating_edges: ResolutionStudioEdgePreview[];
  zero_writeback: boolean;
}

export interface ResolutionStudioCandidate {
  pair_id: string;
  score: number;
  high_confidence: boolean;
  rule: string;
  reason: string;
  evidence: MatchEvidence[];
  left: ResolutionStudioEntitySnapshot;
  right: ResolutionStudioEntitySnapshot;
  breakdown: ResolutionStudioScoreBreakdown;
  merge_preview: ResolutionStudioMergePreview;
}

export interface ResolutionStudioRejection {
  entity_a: string;
  entity_b: string;
  label_a: string;
  label_b: string;
  kind_a: string;
  kind_b: string;
  reason?: string | null;
  created_at: string;
}

export interface ResolutionStudioConflictAssertion {
  assertion_id: string;
  entity_id: string;
  value: string;
  provenance: Provenance;
  provenance_badge: string;
  admiralty?: string | null;
  confidence: Confidence;
  asserted_at: string;
  source_id?: string | null;
  assertion_ref: string;
}

export interface ResolutionStudioPropertyConflict {
  entity_id: string;
  entity_label: string;
  entity_kind: string;
  entity_marking: Marking;
  key: string;
  assertions: ResolutionStudioConflictAssertion[];
}

export interface ResolutionStudioView {
  investigation_id: string;
  max_marking?: Marking | null;
  min_score: number;
  entity_kind?: string | null;
  kpis: ResolutionStudioKpis;
  candidates: ResolutionStudioCandidate[];
  rejections: ResolutionStudioRejection[];
  property_conflicts: ResolutionStudioPropertyConflict[];
}

export interface MergeResolutionResponse {
  resolution: Resolution;
  conflicts: PropertyConflict[];
}

export type EntityMergeStatus = "active" | "unmerged";

export interface RepointedRelationship {
  relationship_id: string;
  original_from_id: string;
  original_to_id: string;
  kind: string;
  new_from_id: string;
  new_to_id: string;
}

export interface RepointedMergeState {
  resolution_id: string;
  property_writes: PropertyWrite[];
  source_writes: string[];
  reparented_assertions: string[];
  aliases_added: string[];
  repointed_relationships: RepointedRelationship[];
}

export interface AbsorbedEntitySnapshot {
  id: string;
  investigation_id: string;
  seq: number;
  kind: string | { other: string };
  canonical_value: string;
  label: string;
  notes: string;
  provenance: Provenance;
  fields: Array<[string, string]> | Record<string, string>;
  source_ids: string[];
  marking: Marking;
  created_at: string;
  updated_at: string;
}

export interface EntityMergeRecord {
  id: string;
  investigation_id: string;
  kept_entity_id: string;
  absorbed_entity_id: string;
  absorbed_entity: AbsorbedEntitySnapshot;
  repointed_state: RepointedMergeState;
  reason: string;
  merged_by: string;
  merged_at: string;
  unmerged_at?: string | null;
  unmerged_by?: string | null;
  unmerge_reason?: string | null;
  /** Present on enriched `/merges` views. */
  status?: EntityMergeStatus;
  survivor?: ObjectSummary;
  actor?: string;
  created_at?: string;
}

export type EntityMergeView = EntityMergeRecord & {
  status: EntityMergeStatus;
  survivor: ObjectSummary;
  actor: string;
  created_at: string;
};

export function deriveEntityMergeStatus(record: EntityMergeRecord): EntityMergeStatus {
  if (record.status === "active" || record.status === "unmerged") {
    return record.status;
  }
  return record.unmerged_at == null ? "active" : "unmerged";
}

export interface UnmergeResult {
  merge: EntityMergeRecord;
  restored_entity: AbsorbedEntitySnapshot;
}

export interface MergeEntitiesResult {
  merge: EntityMergeView;
  survivor: ObjectSummary;
}

export interface UnmergeEntitiesResult {
  merge: EntityMergeView;
  restored_entity: AbsorbedEntitySnapshot;
}

export type SchemaMode = "advisory" | "strict_links";

export type PropertyValueType =
  | "string"
  | "integer"
  | "float"
  | "boolean"
  | "timestamp"
  | "uri"
  | { enum: { values: string[] } };

export interface PropertySchema {
  key: string;
  value_type: PropertyValueType;
  required?: boolean;
  allow_multiple?: boolean;
  description?: string;
}

export interface ObjectTypeSchema {
  name: string;
  description?: string;
  properties: PropertySchema[];
}

export interface LinkTypeSchema {
  kind: string;
  description?: string;
  allowed_sources: string[];
  allowed_targets: string[];
  allow_self_loop?: boolean;
  max_per_source?: number | null;
}

export interface OntologySchema {
  mode: SchemaMode;
  object_types: ObjectTypeSchema[];
  link_types: LinkTypeSchema[];
}

export interface OntologySchemaPage {
  schema: OntologySchema;
  configured: boolean;
  updated_at?: string | null;
}

export interface SchemaConformanceViolation {
  entity_id: string;
  short_ref: string;
  entity_kind: string;
  display_label: string;
  rule: string;
  field?: string | null;
  message: string;
}

export interface SchemaConformanceReport {
  total_checked: number;
  compliant_count: number;
  violation_count: number;
  conformance_pct: number;
  by_kind: Record<string, number>;
  violations: SchemaConformanceViolation[];
}

export interface OntologySchemaSaveResult {
  schema: OntologySchema;
  configured: boolean;
  updated_at: string;
  conformance: SchemaConformanceReport;
}

export type ViolationKind =
  | "invalid_schema_definition"
  | "missing_required_property"
  | "invalid_property_type"
  | "multiple_values_not_allowed"
  | "undeclared_link_kind"
  | "invalid_link_endpoint"
  | "self_loop_not_allowed"
  | "link_cardinality_exceeded";

export type ViolationSeverity = "error" | "warning";

export interface SchemaViolation {
  kind: ViolationKind;
  severity: ViolationSeverity;
  subject_id: string;
  key?: string | null;
  detail: string;
}

export interface RedactionCounts {
  entities: number;
  relationships: number;
  sources: number;
  snapshots: number;
  findings: number;
  notes: number;
  events: number;
  property_assertions: number;
  resolution_rejections: number;
  audit_entries: number;
  hypotheses?: number;
  hypothesis_evidence?: number;
}

export interface RedactionManifest {
  max_marking: Marking;
  redacted_at: string;
  total_redacted: number;
  counts: RedactionCounts;
}

export interface SchemaValidationReport {
  entities_checked: number;
  assertions_checked: number;
  relationships_checked: number;
  violation_count: number;
  by_kind: Record<string, number>;
  conformant: boolean;
  violations: SchemaViolation[];
  redaction_manifest?: RedactionManifest | null;
}

export type ExportFormat =
  | "archive"
  | "stix"
  | "graphml"
  | "csv_nodes"
  | "csv_edges"
  | "html";

export interface ExportDownload {
  blob: Blob;
  filename: string;
  contentType: string;
  redaction?: RedactionManifest | null;
}

export interface ArchiveManifest {
  format: string;
  format_version: number;
  exported_at: string;
  audit_chain_head?: string | null;
  audit_entry_count?: number | null;
  redaction?: RedactionManifest | null;
  data: unknown;
}

export type GovernanceTab =
  | "watchlists"
  | "merges"
  | "schema"
  | "release"
  | "ingest"
  | "custody";

export type CustodyReleaseFormat = "json" | "stix" | "graphml" | "csv" | "html";

export interface CustodyAuditEntryView {
  sequence_index: number;
  seq: number;
  id: string;
  action: string;
  actor: string;
  timestamp: string;
  summary: string;
  prev_hash: string;
  entry_hash: string;
}

export interface CustodyAuditReportView {
  investigation_id: string;
  valid: boolean;
  entry_count: number;
  genesis_hash: string;
  head_hash: string;
  first_broken_index?: number | null;
  failure_reason?: string | null;
  entries: CustodyAuditEntryView[];
  truncated: boolean;
}

export interface ReleaseObjectCounts {
  entities: number;
  relationships: number;
  evidence: number;
  findings: number;
  property_assertions: number;
  audit_entries: number;
}

export interface ReleasePreviewView {
  investigation_id: string;
  ceiling: Marking;
  case_marking: Marking;
  format: string;
  case_exceeds_ceiling: boolean;
  reason?: string | null;
  kept: ReleaseObjectCounts;
  redacted: ReleaseObjectCounts;
  redaction_summary?: RedactionManifest | null;
}

export interface ReleaseExportView {
  investigation_id: string;
  ceiling: Marking;
  format: string;
  filename: string;
  content_type: string;
  payload_sha256: string;
  byte_length: number;
  payload: string;
  redaction_summary: RedactionManifest;
  kept: ReleaseObjectCounts;
  redacted: ReleaseObjectCounts;
  audit_entry_id: string;
}

export interface SignatureVerifyView {
  valid: boolean;
  key_fingerprint: string;
  public_key: string;
  payload_sha256: string;
  reason?: string | null;
}

export interface CustodyReleaseRequest {
  ceiling: Marking;
  format: CustodyReleaseFormat;
  reason?: string;
}

export interface CustodyVerifyRequest {
  attestation?: unknown;
  payload?: string;
  signature_hex?: string;
  public_key: string;
}

export type StructuredIngestFormat = "csv" | "json" | "stix";

export type IngestEntityStatus = "new" | "existing";

export interface IngestEntityPreview {
  kind: string;
  value: string;
  label?: string | null;
  marking: string;
  notes?: string | null;
  status: IngestEntityStatus;
  existing_id?: string | null;
  existing_ref?: string | null;
}

export interface IngestRelationshipPreview {
  from_kind: string;
  from_value: string;
  relation: string;
  to_kind: string;
  to_value: string;
  marking: string;
  notes?: string | null;
  already_present: boolean;
}

export interface IngestRowError {
  line?: number | null;
  message: string;
}

export interface IngestPreviewReport {
  format: string;
  source_label: string;
  provenance: string;
  new_entities: IngestEntityPreview[];
  existing_entities: IngestEntityPreview[];
  new_relationships: IngestRelationshipPreview[];
  row_errors: IngestRowError[];
  skipped_warnings: string[];
  schema_warnings: string[];
}

export interface IngestEntityRef {
  id: string;
  short_ref: string;
  kind: string;
  value: string;
  status: IngestEntityStatus;
}

export interface IngestCommitReport {
  created_entities: number;
  matched_existing_entities: number;
  created_relationships: number;
  source_id: string;
  entity_refs: IngestEntityRef[];
  format: string;
  source_label: string;
  provenance: string;
  skipped_warnings: string[];
  schema_warnings: string[];
}

export interface StructuredIngestRequest {
  format: StructuredIngestFormat;
  payload: string;
  source_label: string;
  provenance?: "external" | "analyst";
  default_marking?: Marking;
}

export interface StixPreviewSummary {
  counts_by_type: Record<string, number>;
  total_objects: number;
  redacted_entities_omitted: number;
  max_marking_applied: string;
  tlp_compliant: boolean;
}

export interface StixIndicatorRow {
  stix_id: string;
  stix_type: string;
  name: string;
  pattern?: string | null;
  value?: string | null;
  marking: string;
  entity_id?: string | null;
  provenance: string;
}

export interface StixPreviewReport {
  bundle: unknown;
  summary: StixPreviewSummary;
  indicators: StixIndicatorRow[];
}

export interface StixImportCandidate {
  kind: string;
  value: string;
  label?: string | null;
  marking: string;
  provenance: string;
  status: IngestEntityStatus;
  potential_duplicate: boolean;
  existing_id?: string | null;
  existing_ref?: string | null;
  stix_id?: string | null;
  stix_type?: string | null;
}

export interface StixSkippedObject {
  stix_type: string;
  stix_id?: string | null;
  reason: string;
}

export interface StixImportPreviewReport {
  zero_writeback: boolean;
  provenance: string;
  never_auto_merge: boolean;
  source_label: string;
  candidates: StixImportCandidate[];
  relationships: IngestRelationshipPreview[];
  potential_duplicates: StixImportCandidate[];
  skipped: StixSkippedObject[];
  skipped_warnings: string[];
  schema_warnings: string[];
  row_errors: IngestRowError[];
}

export interface StixImportRequest {
  bundle?: unknown;
  payload?: unknown;
  source_label?: string;
  provenance?: "external";
  default_marking?: Marking;
  confirm?: boolean;
}

export interface StixImportCommitReport {
  created_entities: number;
  matched_existing_entities: number;
  created_relationships: number;
  skipped_duplicates: number;
  source_id: string;
  provenance: string;
  never_auto_merge: boolean;
  source_label: string;
  payload_sha256: string;
  audit_entry_id: string;
  audit_hash: string;
  entity_refs: IngestEntityRef[];
}

/** Passive collector run ledger row (`GET …/snapshots`). */
export interface CollectorSnapshotCounts {
  entities: number;
  relationships: number;
  assertions: number;
}

export interface CollectorSnapshot {
  id: string;
  investigation_id: string;
  seq: number;
  short_ref: string;
  collector: string;
  target: string;
  title: string;
  kind: string;
  collected_at: string;
  content_hash?: string | null;
  provenance: Provenance;
  status: string;
  summary: CollectorSnapshotCounts;
  snapshot_path?: string | null;
  page_id?: string | null;
  url?: string | null;
}

export interface SnapshotsResponse {
  snapshots: CollectorSnapshot[];
}

export type SnapshotDeltaMode = "time_window" | "source_run";

export interface SnapshotDeltaCounts {
  appeared_entities: number;
  disappeared_entities: number;
  changed_entities: number;
  appeared_relationships: number;
  disappeared_relationships: number;
  added_assertions: number;
  removed_assertions: number;
  changed_assertions: number;
}

export interface DeltaEntity {
  id: string;
  kind: string | { other: string };
  normalized_value: string;
  label: string;
  provenance: Provenance;
  admiralty?: string | null;
  source_ids?: string[];
}

export interface DeltaEntityChange {
  id: string;
  kind: string | { other: string };
  normalized_value: string;
  label: string;
  provenance: Provenance;
  changed_keys: string[];
}

export interface DeltaRelationship {
  id: string;
  kind: string;
  from_id: string;
  to_id: string;
  provenance: Provenance;
  source_ids?: string[];
}

export interface DeltaAssertion {
  id: string;
  entity_id: string;
  key: string;
  value: string;
  provenance: Provenance;
  source_id?: string | null;
  admiralty?: string | null;
}

export interface DeltaAssertionChange {
  entity_id: string;
  key: string;
  base_values: string[];
  head_values: string[];
  base_provenance?: Provenance | null;
  head_provenance?: Provenance | null;
  base_source_id?: string | null;
  head_source_id?: string | null;
  base_admiralty?: string | null;
  head_admiralty?: string | null;
}

export interface SnapshotDelta {
  mode: SnapshotDeltaMode;
  investigation_id: string;
  collector?: string | null;
  max_marking?: Marking | null;
  from?: string | null;
  to?: string | null;
  known_at?: string | null;
  base_source_id?: string | null;
  head_source_id?: string | null;
  counts: SnapshotDeltaCounts;
  appeared_entities: DeltaEntity[];
  disappeared_entities: DeltaEntity[];
  changed_entities: DeltaEntityChange[];
  appeared_relationships: DeltaRelationship[];
  disappeared_relationships: DeltaRelationship[];
  added_assertions: DeltaAssertion[];
  removed_assertions: DeltaAssertion[];
  changed_assertions: DeltaAssertionChange[];
}

export type SnapshotDeltaKind = "added" | "removed" | "changed" | "unchanged";
export type SnapshotDeltaCategory =
  | "entities"
  | "relationships"
  | "assertions";

export type GeoRecordKind = "entity" | "event";

export interface GeoFeature {
  id: string;
  record_kind: GeoRecordKind;
  entity_kind: string;
  label: string;
  short_ref: string;
  lat: number;
  lon: number;
  provenance: Provenance;
  timestamp: string;
  source_count: number;
}

export interface GeoArc {
  relationship_id: string;
  kind: string;
  from_id: string;
  to_id: string;
  from_lat: number;
  from_lon: number;
  to_lat: number;
  to_lon: number;
  distance_km: number;
  provenance: Provenance;
}

export interface GeoBounds {
  min_lat: number;
  max_lat: number;
  min_lon: number;
  max_lon: number;
}

export interface GeoView {
  points: GeoFeature[];
  arcs: GeoArc[];
  geolocated_entities: number;
  geolocated_events: number;
  geolocated_arcs: number;
  total_entities: number;
  bounds: GeoBounds | null;
}

export interface GeoStudioPoint {
  id: string;
  record_kind: GeoRecordKind;
  entity_type: string;
  label: string;
  short_ref: string;
  lat: number;
  lon: number;
  provenance: Provenance;
  marking: Marking;
  confidence: Confidence;
  country?: string | null;
  city?: string | null;
  asn?: string | null;
  cidr?: string | null;
  ip?: string | null;
}

export interface GeoStudioCluster {
  id: string;
  lat: number;
  lon: number;
  member_ids: string[];
  member_count: number;
  max_spread_km: number;
  shared_countries: string[];
  shared_asns: string[];
}

export interface GeoStudioArc {
  relationship_id: string;
  kind: string;
  directed: boolean;
  from_id: string;
  to_id: string;
  from_lat: number;
  from_lon: number;
  to_lat: number;
  to_lon: number;
  distance_km: number;
  provenance: Provenance;
  marking: Marking;
}

export interface GeoStudioRollup {
  key: string;
  entity_count: number;
  mapped_count: number;
  unmapped_count: number;
  tlp_distribution: Record<string, number>;
}

export interface GeoStudioGeoJson {
  type: string;
  features: unknown[];
}

export interface GeoStudioView {
  radius_km: number;
  points: GeoStudioPoint[];
  clusters: GeoStudioCluster[];
  arcs: GeoStudioArc[];
  countries: GeoStudioRollup[];
  asns: GeoStudioRollup[];
  cidrs: GeoStudioRollup[];
  mapped_entities: number;
  mapped_events: number;
  unmapped_entities: number;
  total_entities: number;
  geojson: GeoStudioGeoJson;
}

export type DossierSection =
  | "executive_summary"
  | "key_entities"
  | "competing_hypotheses"
  | "corroboration_and_conflicts"
  | "timeline"
  | "custody_attestation";

export type DossierFormat = "markdown" | "html";

export interface DossierRequest {
  ceiling?: Marking | string;
  title?: string;
  sections?: DossierSection[];
  focus_entity_ids?: string[];
  max_timeline_events?: number;
}

export interface DossierExportRequest extends DossierRequest {
  format: DossierFormat;
  reason: string;
}

export interface DossierCentralEntity {
  id: string;
  name: string;
  kind: string;
  degree: number;
  pagerank: number;
}

export interface DossierSchemaStatus {
  configured: boolean;
  conformance_pct: number;
  violation_count: number;
  total_checked: number;
}

export interface DossierExecutiveSummary {
  total_entities: number;
  total_relationships: number;
  total_evidence: number;
  total_findings: number;
  total_hypotheses: number;
  top_central_entities: DossierCentralEntity[];
  schema_status?: DossierSchemaStatus | null;
  custody_chain_valid: boolean;
  custody_head_hash: string;
}

export interface DossierEntityRow {
  id: string;
  name: string;
  kind: string;
  provenance: Provenance;
  marking: Marking;
  confidence: Confidence;
  degree: number;
  corroborated_count: number;
}

export interface DossierAchSection {
  hypotheses: AchHypothesisRow[];
  diagnostic_evidence: AchEvidenceRow[];
}

export interface AdmiraltyBucket {
  grade: string;
  count: number;
}

export interface DossierPropertyConflict {
  entity_id: string;
  entity_name: string;
  key: string;
  distinct_values: number;
  assertion_count: number;
}

export interface DossierCorroborationSection {
  corroborated: number;
  single_origin_echo: number;
  uncorroborated: number;
  circular_warning_count: number;
  admiralty_distribution: AdmiraltyBucket[];
  open_conflicts: DossierPropertyConflict[];
}

export interface DossierTimelineEvent {
  occurred_at: string;
  kind: string;
  summary: string;
  subject_id?: string | null;
  marking: Marking;
}

export interface DossierCustodyAttestation {
  audit_entry_count: number;
  chain_valid: boolean;
  genesis_hash: string;
  head_hash: string;
  dossier_sha256?: string | null;
}

export interface IntelligenceDossierView {
  investigation_id: string;
  case_name: string;
  title: string;
  effective_marking: Marking;
  ceiling?: Marking | null;
  generated_at: string;
  redacted_entity_count: number;
  redacted_evidence_count: number;
  redacted_relationship_count: number;
  sections: DossierSection[];
  executive_summary?: DossierExecutiveSummary | null;
  key_entities?: DossierEntityRow[] | null;
  competing_hypotheses?: DossierAchSection | null;
  corroboration_and_conflicts?: DossierCorroborationSection | null;
  timeline?: DossierTimelineEvent[] | null;
  custody_attestation?: DossierCustodyAttestation | null;
}

export interface DossierExportView {
  investigation_id: string;
  format: string;
  filename: string;
  content_type: string;
  payload_sha256: string;
  byte_length: number;
  payload: string;
  audit_entry_id: string;
  ceiling?: Marking | null;
}

export type AuditChainStatus = "valid" | "tampered" | "empty";

export interface ProvenanceBreakdown {
  collected: number;
  external: number;
  analyst: number;
  analytical: number;
  agent: number;
}

export interface ArchiveObjectCounts {
  entities: number;
  relationships: number;
  observations: number;
  assertions: number;
  findings: number;
}

export interface CaseStudioSafetyPosture {
  passive_only: boolean;
  offline_local_first: boolean;
  no_silent_ai_writeback: boolean;
  never_auto_merge: boolean;
}

export interface CaseAuditChainStatus {
  investigation_id: string;
  name: string;
  status: AuditChainStatus;
  entry_count: number;
}

export interface CaseStudioDoctor {
  schema_version: number;
  archive_format_version: number;
  total_investigations: number;
  fts5_available: boolean;
  fts5_index_health: string;
  search_index_rows: number;
  all_chains_valid: boolean;
  chains: CaseAuditChainStatus[];
  safety: CaseStudioSafetyPosture;
}

export interface CasePortfolioRow {
  investigation_id: string;
  name: string;
  description: string;
  marking: Marking;
  created_at: string;
  updated_at: string;
  entity_count: number;
  relationship_count: number;
  observation_count: number;
  assertion_count: number;
  finding_count: number;
  pending_ai_proposal_count: number;
  active_watch_alert_count: number;
  merge_ledger_count: number;
  audit_chain_status: AuditChainStatus;
}

export interface CaseStudioKpis {
  total_cases: number;
  total_entities: number;
  pending_ai_reviews: number;
  valid_audit_chains: number;
  tampered_audit_chains: number;
  empty_audit_chains: number;
}

export interface CaseStudioView {
  ceiling: Marking | null;
  doctor: CaseStudioDoctor;
  kpis: CaseStudioKpis;
  cases: CasePortfolioRow[];
  excluded_case_count: number;
}

export interface ArchiveExportPreview {
  zero_writeback: boolean;
  format_version: number;
  tlp_compliant: boolean;
  max_marking: Marking | null;
  included: ArchiveObjectCounts;
  redacted: ArchiveObjectCounts;
  provenance: ProvenanceBreakdown;
  provenance_badges: Record<string, number>;
  payload_sha256: string;
  byte_size: number;
  archive_json: string;
  redaction?: RedactionManifest | null;
}

export interface ArchiveImportPreview {
  zero_writeback: boolean;
  never_overwrites_existing: boolean;
  source_format_version: number;
  proposed_name: string;
  source_investigation_id: string;
  remaps_ids: boolean;
  counts: ArchiveObjectCounts;
  provenance: ProvenanceBreakdown;
  provenance_badges: Record<string, number>;
  tlp_distribution: Record<string, number>;
  payload_sha256: string;
  byte_size: number;
}

export interface ArchiveImportCommitReport {
  investigation_id: string;
  name: string;
  imported: ArchiveObjectCounts;
  provenance: ProvenanceBreakdown;
  payload_sha256: string;
  remapped_ids: boolean;
  never_overwrites_existing: boolean;
  audit_entry_id: string;
  audit_hash: string;
}

export type NotebookCitationKind = "entity" | "evidence" | "hypothesis" | "link";
export type NotebookCitationStatus = "resolved" | "redacted" | "unresolved";
export type NotebookFormat = "markdown" | "html" | "json";

export interface NotebookSectionInput {
  id: string;
  heading: string;
  body: string;
}

export interface NotebookDocumentInput {
  title: string;
  author?: string;
  executive_summary: string;
  sections: NotebookSectionInput[];
  max_marking?: string;
  as_of?: string;
  known_at?: string;
  format?: NotebookFormat;
}

export interface NotebookProvenanceMix {
  collected: number;
  extracted: number;
  analyst: number;
  ai: number;
}

export interface NotebookCitationSummary {
  resolved_count: number;
  redacted_count: number;
  unresolved_count: number;
  provenance_mix: NotebookProvenanceMix;
  ai_citation_warning: boolean;
}

export interface NotebookResolvedCitation {
  index: number;
  token: string;
  citation_kind: NotebookCitationKind;
  id: string;
  status: NotebookCitationStatus;
  label?: string | null;
  object_kind?: string | null;
  provenance?: string | null;
  marking?: Marking | null;
  admiralty?: string | null;
  focus_entity_id?: string | null;
}

export interface NotebookRenderedSection {
  id: string;
  heading: string;
  rendered_body: string;
}

export interface NotebookPreviewView {
  case_id: string;
  case_name: string;
  title: string;
  author?: string | null;
  effective_marking: Marking;
  max_marking?: Marking | null;
  as_of?: string | null;
  known_at?: string | null;
  rendered_summary: string;
  rendered_sections: NotebookRenderedSection[];
  citations: NotebookResolvedCitation[];
  citation_summary: NotebookCitationSummary;
  warnings: string[];
  sha256_preview: string;
}

export interface NotebookExportView {
  filename: string;
  mime_type: string;
  format: string;
  sha256: string;
  bytes: number;
  effective_marking: Marking;
  citation_summary: NotebookCitationSummary;
  content: string;
}

export type LineageCorroborationGrade =
  | "corroborated"
  | "single_source"
  | "ai_only"
  | "unverified";

export interface LineageProvenanceMix {
  collected: number;
  extracted: number;
  analyst: number;
  ai: number;
}

export interface LineageStudioKpis {
  source_count: number;
  evidence_count: number;
  entity_count: number;
  link_count: number;
  corroborated_count: number;
  single_source_count: number;
  ai_only_count: number;
  unverified_count: number;
  provenance_mix: LineageProvenanceMix;
}

export interface LineageNode {
  id: string;
  layer: number;
  kind: string;
  label: string;
  provenance: string;
  marking: Marking;
  admiralty?: string | null;
  corroboration_grade?: LineageCorroborationGrade | string | null;
  distinct_source_count?: number | null;
  target_id?: string | null;
}

export interface LineageEdge {
  from_id: string;
  to_id: string;
  kind: string;
}

export interface LineageDag {
  nodes: LineageNode[];
  edges: LineageEdge[];
}

export interface AdmiraltyCell {
  reliability: string;
  credibility: number;
  evidence_count: number;
  entity_support_count: number;
}

export interface SourceReliabilityProfile {
  source: string;
  evidence_count: number;
  supported_entities: number;
  provenance_mix: LineageProvenanceMix;
  rated_count: number;
  dominant_admiralty?: string | null;
  share_pct: number;
}

export interface CorroborationRiskRow {
  target_kind: "entity" | "hypothesis" | string;
  target_id: string;
  label: string;
  provenance: string;
  marking: Marking;
  corroboration_grade: LineageCorroborationGrade | string;
  distinct_source_count: number;
  evidence_count: number;
  has_ai_provenance: boolean;
  recommendation: string;
}

export interface LineageStudioView {
  case_id: string;
  case_name: string;
  effective_marking: Marking;
  max_marking?: Marking | null;
  as_of?: string | null;
  known_at?: string | null;
  focus_entity_id?: string | null;
  kpis: LineageStudioKpis;
  dag: LineageDag;
  admiralty_matrix: AdmiraltyCell[];
  unrated_evidence_count: number;
  source_profiles: SourceReliabilityProfile[];
  vulnerabilities: CorroborationRiskRow[];
  passive_only: boolean;
  zero_writeback: boolean;
  tlp_enforced: boolean;
}

export type VisualQueryTarget = "entities" | "links" | "evidence";

export interface VisualQuerySpec {
  target?: VisualQueryTarget;
  kinds?: string[];
  provenances?: string[];
  markings?: string[];
  min_confidence?: number;
  value_contains?: string;
  predicate?: string;
  limit?: number;
  max_marking?: Marking;
  as_of?: string;
  known_at?: string;
}

export interface FacetBucket {
  key: string;
  label: string;
  count: number;
}

export interface VisualQueryFacets {
  by_kind: FacetBucket[];
  by_provenance: FacetBucket[];
  by_marking: FacetBucket[];
  by_confidence_band: FacetBucket[];
  top_predicates: FacetBucket[];
}

export interface VisualQueryRow {
  id: string;
  target: string;
  kind: string;
  label: string;
  sublabel: string;
  provenance: string;
  marking: string;
  confidence?: number | null;
  degree: number;
  created_at: string;
}

export interface VisualQueryResultView {
  case_id: string;
  case_name: string;
  effective_marking: Marking;
  target: string;
  compiled_oql: string;
  total_before_filter: number;
  matched_count: number;
  truncated: boolean;
  facets: VisualQueryFacets;
  rows: VisualQueryRow[];
}

export interface Dossier360GradeCount {
  grade: string;
  count: number;
}

export interface Dossier360Identity {
  id: string;
  kind: string;
  label: string;
  value: string;
  marking: Marking;
  provenance: string;
  provenance_badge: string;
  confidence: string;
  aliases: string[];
  tags: string[];
  external_ids: string[];
  created_at: string;
  updated_at: string;
  in_degree: number;
  out_degree: number;
  total_degree: number;
  reliability_posture: string;
  nato_best_grade?: string | null;
  nato_grade_breakdown: Dossier360GradeCount[];
}

export interface Dossier360Assertion {
  id: string;
  key: string;
  value: string;
  provenance: string;
  provenance_badge: string;
  confidence: string;
  source_id?: string | null;
  nato_grade?: string | null;
  asserted_at: string;
  valid_from?: string | null;
  valid_to?: string | null;
  superseded_at?: string | null;
  is_active: boolean;
  evidence_refs: string[];
}

export interface Dossier360PropertyGroup {
  key: string;
  has_conflict: boolean;
  canonical_value?: string | null;
  active: Dossier360Assertion[];
  historical: Dossier360Assertion[];
}

export interface Dossier360Neighbor {
  id: string;
  kind: string;
  label: string;
  value: string;
  marking: Marking;
  provenance: string;
  provenance_badge: string;
}

export interface Dossier360Link {
  id: string;
  predicate: string;
  direction: string;
  neighbor: Dossier360Neighbor;
  confidence: string;
  provenance: string;
  provenance_badge: string;
  nato_grade?: string | null;
  created_at: string;
  valid_from?: string | null;
  valid_to?: string | null;
}

export interface Dossier360RelationshipGroup {
  predicate: string;
  direction: string;
  links: Dossier360Link[];
}

export interface Dossier360EvidenceItem {
  id: string;
  kind: string;
  reference: string;
  title: string;
  source: string;
  collector?: string | null;
  provenance: string;
  provenance_badge: string;
  nato_grade?: string | null;
  collected_at: string;
  excerpt: string;
}

export interface Dossier360CrossCaseHit {
  investigation_id: string;
  investigation_name: string;
  investigation_marking: Marking;
  entity_id: string;
  kind: string;
  label: string;
  value: string;
  match_reason: string;
}

export interface Dossier360HypothesisHit {
  id: string;
  reference: string;
  title: string;
  status: string;
  provenance: string;
  provenance_badge: string;
  marking: Marking;
  stance?: string | null;
}

export interface Dossier360AlertHit {
  id: string;
  rule_name: string;
  severity: string;
  status: string;
  title: string;
  summary: string;
  provenance: string;
  provenance_badge: string;
  created_at: string;
}

export interface Dossier360MergeHit {
  id: string;
  kept_entity_id: string;
  absorbed_entity_id: string;
  kept_label: string;
  absorbed_label: string;
  status: string;
  reason: string;
  merged_by: string;
  merged_at: string;
  unmerged_at?: string | null;
  aliases_added: string[];
}

export interface Dossier360Citation {
  token: string;
  evidence_block: string;
}

export interface Dossier360View {
  case_id: string;
  case_name: string;
  effective_marking: Marking;
  marking_ceiling?: Marking | null;
  as_of?: string | null;
  known_at?: string | null;
  identity: Dossier360Identity;
  properties: Dossier360PropertyGroup[];
  relationships: Dossier360RelationshipGroup[];
  evidence: Dossier360EvidenceItem[];
  cross_case: Dossier360CrossCaseHit[];
  hypotheses: Dossier360HypothesisHit[];
  alerts: Dossier360AlertHit[];
  merges: Dossier360MergeHit[];
  citation: Dossier360Citation;
  visible_entities: Dossier360Neighbor[];
  passive_only: boolean;
  zero_writeback: boolean;
  tlp_enforced: boolean;
}

export type PathWeightMode = "hops" | "confidence" | "provenance_weighted";

export interface PathfindingEntity {
  id: string;
  kind: string;
  label: string;
  value: string;
  marking: Marking;
  provenance: string;
  provenance_badge: string;
}

export interface PathfindingEdge {
  relationship_id: string;
  from_id: string;
  to_id: string;
  predicate: string;
  confidence: string;
  provenance: string;
  provenance_badge: string;
  reversed: boolean;
  weight: number;
}

export interface PathfindingPath {
  rank: number;
  hop_count: number;
  total_weight: number;
  min_confidence: string;
  worst_provenance: string;
  has_ai_dependency: boolean;
  nodes: PathfindingEntity[];
  edges: PathfindingEdge[];
}

export interface PathfindingChokepoint {
  entity: PathfindingEntity;
  path_count: number;
  path_coverage_ratio: number;
  is_mandatory_chokepoint: boolean;
}

export interface PathfindingSpec {
  source_entity_id: string;
  target_entity_id: string;
  max_hops?: number;
  max_paths?: number;
  direction?: PathDirection;
  weight_mode?: PathWeightMode;
  allowed_predicates?: string[];
  exclude_entity_ids?: string[];
  marking_ceiling?: Marking;
  max_marking?: Marking;
  as_of?: string;
  known_at?: string;
}

export type CompareVerdict = "strong_overlap" | "moderate_overlap" | "weak_overlap" | "disjoint";

export type ComparePropertyStatus = "identical" | "partial_overlap" | "divergent" | "unique";

export interface CompareEntityRef {
  id: string;
  kind: string;
  label: string;
  value: string;
  marking: Marking;
  provenance: string;
  provenance_badge: string;
}

export interface CompareEntityProfile {
  id: string;
  kind: string;
  value: string;
  label: string;
  marking: Marking;
  provenance: string;
  provenance_badge: string;
  confidence: string;
  in_degree: number;
  out_degree: number;
  evidence_count: number;
  best_nato_grade?: string | null;
  reliability_posture: string;
  first_seen: string;
  last_seen: string;
  aliases: string[];
  tags: string[];
}

export interface ComparePairwise {
  left_id: string;
  right_id: string;
  shared_neighbor_count: number;
  neighbor_jaccard: number;
  shared_evidence_count: number;
  evidence_jaccard: number;
  shared_property_value_count: number;
  property_conflict_count: number;
  direct_link_count: number;
  direct_predicates: string[];
  shortest_hop_distance?: number | null;
  composite_similarity: number;
  verdict: CompareVerdict | string;
}

export interface ComparePropertyValue {
  value: string;
  provenance: string;
  provenance_badge: string;
  nato_grade?: string | null;
}

export interface ComparePropertyCell {
  entity_id: string;
  values: ComparePropertyValue[];
}

export interface ComparePropertyDiff {
  key: string;
  status: ComparePropertyStatus | string;
  cells: ComparePropertyCell[];
}

export interface CompareSharedNeighbor {
  entity: CompareEntityRef;
  connected_entity_ids: string[];
  predicates: string[];
}

export interface CompareSharedEvidence {
  id: string;
  kind: string;
  reference: string;
  title: string;
  provenance: string;
  provenance_badge: string;
  nato_grade?: string | null;
  collected_at: string;
  connected_entity_ids: string[];
}

export interface CompareDirectLink {
  id: string;
  from_id: string;
  to_id: string;
  predicate: string;
  confidence: string;
  provenance: string;
  provenance_badge: string;
}

export interface CompareEntitiesSpec {
  entity_ids: string[];
  marking_ceiling?: Marking;
  max_marking?: Marking;
  as_of?: string;
  known_at?: string;
}

export interface CompareEntitiesView {
  case_id: string;
  case_name: string;
  effective_marking: Marking;
  marking_ceiling?: Marking | null;
  as_of?: string | null;
  known_at?: string | null;
  entities: CompareEntityProfile[];
  pairwise: ComparePairwise[];
  property_diffs: ComparePropertyDiff[];
  shared_neighbors: CompareSharedNeighbor[];
  shared_evidence: CompareSharedEvidence[];
  direct_links: CompareDirectLink[];
  visible_entities: CompareEntityRef[];
  passive_only: boolean;
  zero_writeback: boolean;
  tlp_enforced: boolean;
}

export interface PathfindingView {
  case_id: string;
  case_name: string;
  effective_marking: Marking;
  marking_ceiling?: Marking | null;
  as_of?: string | null;
  known_at?: string | null;
  source: PathfindingEntity;
  target: PathfindingEntity;
  direction: PathDirection;
  weight_mode: PathWeightMode;
  max_hops: number;
  max_paths: number;
  allowed_predicates: string[];
  exclude_entity_ids: string[];
  paths: PathfindingPath[];
  chokepoints: PathfindingChokepoint[];
  min_edge_cut: number;
  min_vertex_cut: number;
  mandatory_cut_vertices: PathfindingEntity[];
  visible_entities: PathfindingEntity[];
  available_predicates: string[];
  passive_only: boolean;
  zero_writeback: boolean;
  tlp_enforced: boolean;
}

export type BlueprintItemPresence = "new" | "already_present";

export type BlueprintComponentKind =
  | "schema_object"
  | "schema_link"
  | "watchlist"
  | "saved_view"
  | "hypothesis";

export interface BlueprintComponentItem {
  kind: BlueprintComponentKind;
  slug: string;
  title: string;
  presence?: BlueprintItemPresence | null;
}

export interface BlueprintStudioCard {
  id: string;
  title: string;
  category: string;
  summary: string;
  recommended_collectors: string[];
  schema_objects: BlueprintComponentItem[];
  schema_links: BlueprintComponentItem[];
  watchlists: BlueprintComponentItem[];
  views: BlueprintComponentItem[];
  hypotheses: BlueprintComponentItem[];
  component_count: number;
  new_count?: number | null;
  already_present_count?: number | null;
}

export interface BlueprintStudioView {
  passive_only: boolean;
  no_active_collectors: boolean;
  no_ai_writeback: boolean;
  investigation_id?: string | null;
  max_marking?: Marking | null;
  blueprints: BlueprintStudioCard[];
}

export interface BlueprintPlanItem {
  kind: BlueprintComponentKind;
  slug: string;
  title: string;
}

export interface BlueprintApplyRequest {
  blueprint_id: string;
  dry_run?: boolean;
  include_schemas?: boolean;
  include_watchlists?: boolean;
  include_views?: boolean;
  include_hypotheses?: boolean;
  marking?: Marking;
  actor?: string;
  reason?: string;
}

export interface BlueprintApplyReport {
  blueprint_id: string;
  dry_run: boolean;
  passive_only: boolean;
  no_active_collectors: boolean;
  no_ai_writeback: boolean;
  include_schemas: boolean;
  include_watchlists: boolean;
  include_views: boolean;
  include_hypotheses: boolean;
  marking?: Marking | null;
  would_create: BlueprintPlanItem[];
  would_skip: BlueprintPlanItem[];
  created: BlueprintPlanItem[];
  skipped: BlueprintPlanItem[];
  created_count: number;
  skipped_count: number;
  would_create_count: number;
  would_skip_count: number;
}

export interface AuditStudioChainVerification {
  verified: boolean;
  total_events: number;
  verified_events: number;
  genesis_hash: string;
  tip_hash: string;
  first_broken_seq?: number | null;
  failure_reason?: string | null;
}

export interface AuditStudioActivityBucket {
  date: string;
  count: number;
}

export interface AuditStudioSummary {
  filtered_count: number;
  unique_actors: number;
  event_kind_counts: Record<string, number>;
  actor_counts: Record<string, number>;
  sensitive_event_count: number;
  activity_buckets: AuditStudioActivityBucket[];
}

export interface AuditStudioEvent {
  seq: number;
  timestamp: string;
  event_kind: string;
  actor: string;
  reason: string;
  target_id?: string | null;
  prev_hash: string;
  event_hash: string;
  chain_ok: boolean;
  redacted_target: boolean;
  summary: string;
  details: Record<string, string>;
}

export interface AuditStudioView {
  investigation_id: string;
  passive_only: boolean;
  zero_writeback: boolean;
  tlp_enforced: boolean;
  marking_ceiling?: Marking | null;
  chain_verification: AuditStudioChainVerification;
  summary: AuditStudioSummary;
  events: AuditStudioEvent[];
  available_kinds: string[];
  available_actors: string[];
}

export interface TemporalReplayQuery {
  max_frames?: number;
  known_at?: string;
  from?: string;
  to?: string;
  kind?: string;
  min_confidence?: string;
  focus_entity_id?: string;
  marking_ceiling?: Marking;
  max_marking?: Marking;
}

export interface TemporalReplayMetrics {
  entity_count: number;
  relationship_count: number;
  evidence_count: number;
  hypothesis_count: number;
  ai_only_entity_count: number;
  connected_components: number;
  density: number;
  max_degree: number;
}

export interface TemporalReplayPropertyChange {
  entity_id: string;
  key: string;
  provenance: string;
  provenance_badge: string;
}

export interface TemporalReplayDelta {
  added_entities: string[];
  removed_entities: string[];
  added_relationships: string[];
  removed_relationships: string[];
  property_changes: TemporalReplayPropertyChange[];
  new_evidence_ids: string[];
}

export interface TemporalReplayNode {
  id: string;
  label: string;
  kind: string;
  provenance: string;
  provenance_badge: string;
  confidence: string;
  degree: number;
  status: "added" | "persisted" | "changed" | string;
  in_focus_neighborhood: boolean;
}

export interface TemporalReplayEdge {
  id: string;
  source_id: string;
  target_id: string;
  kind: string;
  provenance: string;
  provenance_badge: string;
  confidence: string;
  status: "added" | "persisted" | string;
}

export interface TemporalReplayFrame {
  index: number;
  timestamp: string;
  label: string;
  metrics: TemporalReplayMetrics;
  delta_from_prev: TemporalReplayDelta;
  nodes: TemporalReplayNode[];
  edges: TemporalReplayEdge[];
}

export interface TemporalReplaySummary {
  total_frames: number;
  peak_entities: number;
  peak_relationships: number;
  net_entity_growth: number;
  net_relationship_growth: number;
  most_active_frame_index: number;
  provenance_mix: {
    collected: number;
    external: number;
    analyst: number;
    analytical: number;
    agent: number;
  };
}

export interface TemporalReplayView {
  investigation_id: string;
  marking_ceiling?: Marking | null;
  known_at?: string | null;
  window_start?: string | null;
  window_end?: string | null;
  total_candidate_timestamps: number;
  downsampled: boolean;
  summary: TemporalReplaySummary;
  frames: TemporalReplayFrame[];
  passive_only: boolean;
  zero_writeback: boolean;
  tlp_enforced: boolean;
}

export type HealthCategory =
  | "provenance"
  | "corroboration"
  | "conflicts"
  | "topology"
  | "freshness"
  | "hypotheses"
  | "nato_grading";

export type HealthSeverity = "critical" | "high" | "medium" | "low";

export type HealthSubjectKind =
  | "entity"
  | "relationship"
  | "evidence"
  | "hypothesis"
  | "investigation";

export type HealthRecommendedStudio =
  | "dossier360"
  | "lineage"
  | "resolution"
  | "ach"
  | "evidence"
  | "graph";

export type HealthDimensionStatus = "pass" | "warn" | "fail";

export interface HealthFinding {
  id: string;
  category: HealthCategory;
  severity: HealthSeverity;
  title: string;
  summary: string;
  subject_kind: HealthSubjectKind;
  subject_id: string;
  subject_label: string;
  provenance: string;
  provenance_badge: string;
  remediation_hint: string;
  recommended_studio: HealthRecommendedStudio;
}

export interface HealthDimensionScore {
  category: HealthCategory;
  score: number;
  status: HealthDimensionStatus;
  finding_count: number;
  weight: number;
}

export interface HealthCounts {
  total_findings: number;
  critical: number;
  high: number;
  medium: number;
  low: number;
  visible_entities: number;
  visible_relationships: number;
  visible_evidence: number;
  visible_hypotheses: number;
  corroborated_entity_ratio: number;
  nato_graded_evidence_ratio: number;
  ai_only_entity_ratio: number;
}

export interface HealthScorecard {
  overall_score: number;
  grade: string;
  counts: HealthCounts;
  findings: HealthFinding[];
}

export interface OntologyHealthView {
  investigation_id: string;
  marking_ceiling?: Marking | null;
  as_of?: string | null;
  known_at?: string | null;
  stale_days: number;
  reference_time: string;
  scorecard: HealthScorecard;
  dimensions: HealthDimensionScore[];
  passive_only: boolean;
  zero_writeback: boolean;
  tlp_enforced: boolean;
}

export interface HealthStudioQuery {
  as_of?: string;
  known_at?: string;
  stale_days?: number;
  severity?: string;
  category?: string;
  marking_ceiling?: Marking;
  max_marking?: Marking;
}

export interface RelationshipKindCount {
  kind: string;
  count: number;
}

export interface RelationshipProvenanceCount {
  provenance: string;
  badge: string;
  count: number;
}

export interface RelationshipStudioSummary {
  total_relationships: number;
  corroborated_count: number;
  uncorroborated_count: number;
  ai_only_count: number;
  reciprocal_pair_count: number;
  average_confidence: number;
  by_kind: RelationshipKindCount[];
  by_provenance: RelationshipProvenanceCount[];
}

export interface AdjacencyMatrixCell {
  source_kind: string;
  target_kind: string;
  count: number;
  corroborated_count: number;
  ai_only_count: number;
  avg_confidence: number;
}

export interface RelationshipAdjacencyMatrix {
  kinds: string[];
  cells: AdjacencyMatrixCell[];
}

export interface RelationshipIntelRow {
  id: string;
  kind: string;
  source_id: string;
  source_label: string;
  source_kind: string;
  target_id: string;
  target_label: string;
  target_kind: string;
  provenance: string;
  provenance_badge: string;
  confidence: number;
  marking: Marking | string;
  valid_from?: string | null;
  valid_until?: string | null;
  created_at: string;
  corroborating_evidence_count: number;
  has_reciprocal: boolean;
  risk_flags: string[];
  rationale?: string | null;
}

export interface RelationshipStudioView {
  investigation_id: string;
  marking_ceiling?: Marking | null;
  as_of?: string | null;
  known_at?: string | null;
  total_visible_relationships: number;
  filtered_count: number;
  truncated: boolean;
  summary: RelationshipStudioSummary;
  adjacency_matrix: RelationshipAdjacencyMatrix;
  relationships: RelationshipIntelRow[];
  passive_only: boolean;
  zero_writeback: boolean;
  tlp_enforced: boolean;
}

export interface RelationshipStudioQuery {
  as_of?: string;
  known_at?: string;
  kind?: string;
  source_kind?: string;
  target_kind?: string;
  provenance?: string;
  min_confidence?: string;
  uncorroborated_only?: boolean;
  risk?: string;
  q?: string;
  limit?: number;
  marking_ceiling?: Marking;
  max_marking?: Marking;
}

export interface EvidenceVaultSourceCount {
  source: string;
  count: number;
}

export interface EvidenceVaultProvenanceCount {
  provenance: string;
  badge: string;
  count: number;
}

export interface EvidenceVaultNatoCell {
  reliability: string;
  credibility: string;
  code: string;
  count: number;
}

export interface EvidenceVaultSummary {
  total_evidence: number;
  hashed_count: number;
  duplicate_hash_group_count: number;
  unlinked_count: number;
  nato_graded_count: number;
  weak_nato_count: number;
  stale_count: number;
  by_source: EvidenceVaultSourceCount[];
  by_provenance: EvidenceVaultProvenanceCount[];
  nato_matrix: EvidenceVaultNatoCell[];
}

export interface EvidenceVaultDuplicateGroup {
  content_hash: string;
  count: number;
  evidence_ids: string[];
}

export interface EvidenceVaultLinkedEntity {
  id: string;
  label: string;
  kind: string;
}

export interface EvidenceVaultItem {
  id: string;
  source: string;
  title: string;
  provenance: string;
  provenance_badge: string;
  marking: Marking | string;
  collected_at: string;
  created_at: string;
  content_hash?: string | null;
  content_bytes: number;
  locator?: string | null;
  nato_reliability?: string | null;
  nato_credibility?: string | null;
  nato_code?: string | null;
  linked_entities: EvidenceVaultLinkedEntity[];
  linked_relationship_count: number;
  linked_hypothesis_count: number;
  flags: string[];
  excerpt?: string | null;
}

export interface EvidenceVaultView {
  investigation_id: string;
  marking_ceiling?: Marking | null;
  as_of?: string | null;
  known_at?: string | null;
  stale_days: number;
  total_visible_evidence: number;
  filtered_count: number;
  truncated: boolean;
  summary: EvidenceVaultSummary;
  duplicate_groups: EvidenceVaultDuplicateGroup[];
  items: EvidenceVaultItem[];
  passive_only: boolean;
  zero_writeback: boolean;
  tlp_enforced: boolean;
}

export interface EvidenceVaultQuery {
  as_of?: string;
  known_at?: string;
  stale_days?: number;
  provenance?: string;
  source?: string;
  nato_reliability?: string;
  flag?: string;
  q?: string;
  limit?: number;
  marking_ceiling?: Marking;
  max_marking?: Marking;
}

export type BulkTriageOperation =
  | { type: "set_marking"; marking: Marking | string }
  | { type: "add_tags"; tags: string[] }
  | { type: "remove_tags"; tags: string[] }
  | { type: "set_confidence"; confidence: number }
  | { type: "append_analyst_note"; note: string }
  | { type: "add_to_watchlist"; watchlist_name: string; rationale?: string };

export interface BulkTriageRequest {
  entity_ids: string[];
  operation: BulkTriageOperation;
  dry_run?: boolean;
  reason?: string;
  marking_ceiling?: Marking;
  max_marking?: Marking;
}

export interface BulkTriageFieldDiff {
  field: string;
  before: string;
  after: string;
}

export interface BulkTriageItemDiff {
  entity_id: string;
  label: string;
  kind: string;
  provenance: string;
  provenance_badge: string;
  changed: boolean;
  before_summary: string;
  after_summary: string;
  field_diffs: BulkTriageFieldDiff[];
}

export interface BulkTriageView {
  investigation_id: string;
  dry_run: boolean;
  applied: boolean;
  operation_summary: string;
  reason: string | null;
  audit_event_id: string | null;
  counts: { targeted: number; changed: number; unchanged: number };
  items: BulkTriageItemDiff[];
  marking_ceiling: Marking | null;
  provenance_preserved: boolean;
  tlp_enforced: boolean;
}

export interface AssertionConflictCandidate {
  assertion_id: string;
  entity_id: string;
  key: string;
  value: string;
  normalized_value: string;
  provenance: string;
  provenance_badge: string;
  confidence: string;
  nato_grade?: string | null;
  evidence_count: number;
  source_id?: string | null;
  asserted_by: string;
  valid_from?: string | null;
  valid_to?: string | null;
  recorded_at: string;
  active: boolean;
}

export interface AssertionConflictRecommendedWinner {
  assertion_id: string;
  value: string;
  provenance: string;
  provenance_badge: string;
  advisory: boolean;
  reason: string;
}

export interface AssertionConflictGroup {
  group_id: string;
  entity_id: string;
  entity_kind: string;
  entity_label: string;
  key: string;
  conflict_kind: string;
  severity: string;
  resolved: boolean;
  distinct_value_count: number;
  recommended_winner: AssertionConflictRecommendedWinner;
  candidates: AssertionConflictCandidate[];
}

export interface AssertionConflictSummary {
  total_assertions: number;
  active_conflicts: number;
  high_severity_conflicts: number;
  ai_vs_collected_conflicts: number;
  affected_entities: number;
  resolved_conflicts: number;
  top_conflicting_keys: Array<{ key: string; count: number }>;
  by_provenance: Array<{ provenance: string; badge: string; count: number }>;
  by_nato: Array<{ grade: string; count: number }>;
}

export interface AssertionConflictStudioView {
  investigation_id: string;
  marking_ceiling?: Marking | null;
  as_of?: string | null;
  known_at?: string | null;
  include_resolved: boolean;
  total_visible_assertions: number;
  filtered_count: number;
  truncated: boolean;
  summary: AssertionConflictSummary;
  conflicts: AssertionConflictGroup[];
  recommended_winner_advisory_only: boolean;
  never_auto_applied: boolean;
  passive_only: boolean;
  zero_writeback: boolean;
  tlp_enforced: boolean;
}

export interface AssertionConflictStudioQuery {
  as_of?: string;
  known_at?: string;
  severity?: string;
  conflict_kind?: string;
  entity_kind?: string;
  key?: string;
  provenance?: string;
  q?: string;
  include_resolved?: boolean;
  limit?: number;
  marking_ceiling?: Marking;
  max_marking?: Marking;
}

export type AssertionConflictResolveOperation =
  | {
      type: "confirm_winner";
      entity_id: string;
      key: string;
      winning_assertion_id: string;
      supersede_competing: boolean;
      rationale: string;
    }
  | {
      type: "retire_assertion";
      entity_id: string;
      assertion_id: string;
      rationale: string;
    };

export interface AssertionConflictResolveRequest {
  dry_run: boolean;
  operation: AssertionConflictResolveOperation;
  marking_ceiling?: Marking;
  max_marking?: Marking;
}

export interface AssertionConflictResolveView {
  investigation_id: string;
  dry_run: boolean;
  applied: boolean;
  operation: string;
  rationale: string;
  entity_id: string;
  key?: string | null;
  winning_assertion_id?: string | null;
  retired_assertion_id?: string | null;
  inserted_analyst_assertion?: AssertionConflictCandidate | null;
  superseded_assertion_ids: string[];
  preserved_original_assertion_ids: string[];
  projected_value?: string | null;
  audit_event_id?: string | null;
  marking_ceiling?: Marking | null;
  original_assertions_preserved: boolean;
  ai_never_relabelled_collected: boolean;
  recommended_winner_advisory_only: boolean;
  tlp_enforced: boolean;
}

export type ReleaseGateStatus = "pass" | "warn" | "block";

export type ReleaseVerdict = "ready" | "ready_with_warnings" | "blocked";

export interface ReleaseRedactionBucket {
  included: number;
  redacted: number;
}

export interface ReleaseRedactionPreview {
  release_ceiling: Marking;
  entities: ReleaseRedactionBucket;
  relationships: ReleaseRedactionBucket;
  evidence: ReleaseRedactionBucket;
  assertions: ReleaseRedactionBucket;
  redaction_rate_pct: number;
}

export interface ReleaseGateResult {
  gate_id: string;
  title: string;
  category: string;
  status: ReleaseGateStatus;
  score_weight: number;
  earned_points: number;
  summary: string;
  metric_label: string;
  affected_count: number;
  remediation_studio: string;
  remediation_hint: string;
  affected_ids: string[];
  affected_labels: string[];
}

export interface ReleaseGateCounts {
  passed: number;
  warned: number;
  blocked: number;
}

export interface ReleaseRemediationItem {
  gate_id: string;
  status: ReleaseGateStatus;
  title: string;
  remediation_studio: string;
  remediation_hint: string;
  affected_count: number;
}

export interface ReleaseReadinessView {
  investigation_id: string;
  marking_ceiling?: Marking | null;
  release_ceiling: Marking;
  as_of?: string | null;
  known_at?: string | null;
  strict: boolean;
  verdict: ReleaseVerdict;
  readiness_score: number;
  gate_counts: ReleaseGateCounts;
  audit_chain_head_hash: string;
  audit_entry_count: number;
  redaction_preview: ReleaseRedactionPreview;
  gates: ReleaseGateResult[];
  remediation_queue: ReleaseRemediationItem[];
  passive_only: boolean;
  zero_writeback: boolean;
  tlp_enforced: boolean;
}

export interface ReleaseReadinessQuery {
  as_of?: string;
  known_at?: string;
  strict?: boolean;
  release_ceiling?: Marking;
  target_marking?: Marking;
  marking_ceiling?: Marking;
  max_marking?: Marking;
}

export type CaseCompareMatchMode = "exact" | "normalized" | "identifier";

export type CaseCompareMatchReason = "same_id" | "canonical_label" | "shared_identifier";

export type CaseCompareDiffKind = "conflict" | "left_only" | "right_only";

export interface CaseCompareAttributeDiff {
  key: string;
  left_value?: string | null;
  right_value?: string | null;
  diff_kind: CaseCompareDiffKind;
}

export interface CaseCompareEntitySide {
  id: string;
  kind: string;
  label: string;
  value: string;
  marking: Marking;
  provenance: string;
  provenance_badge: string;
  confidence: string;
  degree: number;
}

export interface CaseCompareMatchedPair {
  match_reason: CaseCompareMatchReason;
  left: CaseCompareEntitySide;
  right: CaseCompareEntitySide;
  attribute_diffs: CaseCompareAttributeDiff[];
  divergent: boolean;
}

export interface CaseCompareExclusiveEntity {
  entity: CaseCompareEntitySide;
}

export interface CaseCompareSharedEvidence {
  match_key: string;
  match_kind: string;
  left_id: string;
  right_id: string;
  left_title: string;
  right_title: string;
  left_provenance: string;
  right_provenance: string;
  left_provenance_badge: string;
  right_provenance_badge: string;
  left_nato_grade?: string | null;
  right_nato_grade?: string | null;
  content_hash?: string | null;
  canonical_uri?: string | null;
}

export interface CaseCompareKindBreakdown {
  kind: string;
  shared: number;
  left_only: number;
  right_only: number;
}

export interface CaseCompareKpis {
  left_entity_count: number;
  right_entity_count: number;
  shared_entity_count: number;
  left_only_entity_count: number;
  right_only_entity_count: number;
  divergent_entity_count: number;
  total_attribute_conflicts: number;
  shared_evidence_count: number;
  entity_jaccard_pct: number;
  evidence_jaccard_pct: number;
  kind_breakdown: CaseCompareKindBreakdown[];
}

export interface CaseCompareView {
  left_investigation_id: string;
  right_investigation_id: string;
  left_investigation_name: string;
  right_investigation_name: string;
  left_marking: Marking;
  right_marking: Marking;
  marking_ceiling?: Marking | null;
  match_mode: CaseCompareMatchMode;
  entity_kind?: string | null;
  q?: string | null;
  limit: number;
  truncated: boolean;
  kpis: CaseCompareKpis;
  matched: CaseCompareMatchedPair[];
  left_only: CaseCompareExclusiveEntity[];
  right_only: CaseCompareExclusiveEntity[];
  shared_evidence: CaseCompareSharedEvidence[];
  passive_only: boolean;
  zero_writeback: boolean;
  tlp_enforced: boolean;
}

export interface CaseCompareQuery {
  marking_ceiling?: Marking;
  max_marking?: Marking;
  match_mode?: CaseCompareMatchMode;
  entity_kind?: string;
  q?: string;
  limit?: number;
}

export type AchImpactTier = "critical_flip" | "high_leverage" | "moderate" | "non_diagnostic";

export type AchFragilityVerdict = "robust" | "sensitive" | "fragile" | "insufficient_data";

export type AchStressScenarioId =
  | "baseline"
  | "no_ai_evidence"
  | "high_reliability_only"
  | "nato_weighted"
  | "deception_stress";

export type AchOverrideRating = "consistent" | "inconsistent" | "neutral";

export interface AchSensitivityHypothesisScore {
  hypothesis_id: string;
  title: string;
  inconsistency_score: number;
  consistency_count: number;
  support_score: number;
  rank: number;
}

export interface AchLeaveOneOutRow {
  evidence_id: string;
  evidence_kind: string;
  label: string;
  provenance: Provenance;
  nato_grade?: string | null;
  diagnosticity_score: number;
  flips_leader: boolean;
  new_leader_id?: string | null;
  new_leader_title?: string | null;
  lead_margin_delta: number;
  impact_tier: AchImpactTier;
}

export interface AchStressTestResult {
  scenario_id: AchStressScenarioId;
  leader_id?: string | null;
  leader_title?: string | null;
  leader_changed: boolean;
  lead_margin: number;
  included_evidence_count: number;
  ranking: AchSensitivityHypothesisScore[];
}

export interface AchSensitivityView {
  investigation_id: string;
  marking_ceiling?: Marking | null;
  nato_weighted: boolean;
  q?: string | null;
  baseline_ranking: AchSensitivityHypothesisScore[];
  baseline_leader_id?: string | null;
  baseline_leader_title?: string | null;
  lead_margin: number;
  leave_one_out: AchLeaveOneOutRow[];
  stress_tests: AchStressTestResult[];
  robustness_score: number;
  fragility_verdict: AchFragilityVerdict;
  visible_hypothesis_count: number;
  visible_evidence_count: number;
  passive_only: boolean;
  zero_writeback: boolean;
  tlp_enforced: boolean;
}

export interface AchSensitivityQuery {
  marking_ceiling?: Marking;
  max_marking?: Marking;
  nato_weighted?: boolean;
  q?: string;
}

export interface AchRatingOverride {
  evidence_id: string;
  hypothesis_id: string;
  rating: AchOverrideRating;
}

export interface AchSimulateRequest {
  marking_ceiling?: Marking;
  max_marking?: Marking;
  excluded_evidence_ids?: string[];
  exclude_provenances?: string[];
  min_nato_reliability?: string;
  nato_weighted?: boolean;
  rating_overrides?: AchRatingOverride[];
}

export interface AchSimulateView {
  investigation_id: string;
  marking_ceiling?: Marking | null;
  nato_weighted: boolean;
  baseline_ranking: AchSensitivityHypothesisScore[];
  simulated_ranking: AchSensitivityHypothesisScore[];
  leader_changed: boolean;
  baseline_leader?: AchSensitivityHypothesisScore | null;
  simulated_leader?: AchSensitivityHypothesisScore | null;
  lead_margin_before: number;
  lead_margin_after: number;
  applied_override_count: number;
  excluded_evidence_count: number;
  passive_only: boolean;
  zero_writeback: boolean;
  tlp_enforced: boolean;
}

export type EgoNetworkDirection = "both" | "outbound" | "inbound";

export interface EgoNetworkQuery {
  hops?: number;
  direction?: EgoNetworkDirection;
  entity_kinds?: string;
  relation_kinds?: string;
  provenance?: string;
  as_of?: string;
  known_at?: string;
  marking_ceiling?: Marking;
  max_marking?: Marking;
  max_nodes?: number;
}

export interface EgoNetworkNode {
  entity_id: string;
  label: string;
  kind: string;
  hop_distance: number;
  provenance: string;
  provenance_badge: string;
  confidence: string;
  in_degree: number;
  out_degree: number;
  is_frontier: boolean;
  unexplored_degree: number;
}

export interface EgoNetworkEdge {
  relationship_id: string;
  from_id: string;
  to_id: string;
  kind: string;
  provenance: string;
  provenance_badge: string;
  confidence: string;
}

export interface EgoNetworkRingSummary {
  hop: number;
  node_count: number;
  edge_count: number;
  entity_kinds: Record<string, number>;
}

export interface EgoNetworkBridgingNeighbor {
  entity_id: string;
  label: string;
  kind: string;
  reached_far_nodes: number;
  hop_distance: number;
}

export interface EgoNetworkKpis {
  total_nodes: number;
  total_edges: number;
  ego_density: number;
  clustering_coefficient: number;
  frontier_count: number;
  truncated: boolean;
  truncated_node_count: number;
}

export interface EgoNetworkSelectorEntity {
  entity_id: string;
  label: string;
  kind: string;
  degree: number;
}

export interface EgoNetworkView {
  investigation_id: string;
  case_name: string;
  effective_marking: Marking;
  marking_ceiling?: Marking | null;
  as_of?: string | null;
  known_at?: string | null;
  seed_entity_id: string;
  hops: number;
  direction: EgoNetworkDirection;
  entity_kinds: string[];
  relation_kinds: string[];
  provenances: string[];
  max_nodes: number;
  nodes: EgoNetworkNode[];
  edges: EgoNetworkEdge[];
  ring_summary: EgoNetworkRingSummary[];
  bridging_neighbors: EgoNetworkBridgingNeighbor[];
  kpis: EgoNetworkKpis;
  visible_entities: EgoNetworkSelectorEntity[];
  available_entity_kinds: string[];
  available_relation_kinds: string[];
  truncated: boolean;
  truncated_node_count: number;
  passive_only: boolean;
  zero_writeback: boolean;
  tlp_enforced: boolean;
}

export type TemporalAnomalyBucket = "hour" | "day" | "week";
export type TemporalAnomalyKind =
  | "activity_burst"
  | "dormancy_drop"
  | "co_occurrence_spike"
  | "relationship_surge";
export type TemporalAnomalySeverity = "critical" | "high" | "medium" | "low";

export interface TemporalAnomalyQuery {
  bucket?: TemporalAnomalyBucket;
  window?: number;
  z_threshold?: number;
  min_events?: number;
  entity_id?: string;
  entity_kinds?: string;
  provenance?: string;
  as_of?: string;
  known_at?: string;
  marking_ceiling?: Marking;
  max_marking?: Marking;
  max_anomalies?: number;
}

export interface TemporalAnomalyProvenanceMix {
  collected: number;
  external: number;
  analyst: number;
  analytical: number;
  agent: number;
}

export interface TemporalAnomalySeriesBucket {
  bucket_start: string;
  bucket_end: string;
  event_count: number;
  relationship_count: number;
  evidence_count: number;
  total_count: number;
  baseline_mean: number;
  z_score: number;
  anomaly_count: number;
}

export interface TemporalAnomaly {
  id: string;
  kind: TemporalAnomalyKind;
  severity: TemporalAnomalySeverity;
  score: number;
  explanation: string;
  bucket_start: string;
  bucket_end: string;
  baseline_mean: number;
  baseline_stddev: number;
  observed_count: number;
  z_score: number;
  provenance_mix: TemporalAnomalyProvenanceMix;
  entity_ids: string[];
  event_ids: string[];
  relationship_ids: string[];
  evidence_ids: string[];
  scope: string;
}

export interface TemporalAnomalySummary {
  anomaly_count: number;
  critical_count: number;
  high_count: number;
  medium_count: number;
  low_count: number;
  activity_burst_count: number;
  dormancy_drop_count: number;
  co_occurrence_spike_count: number;
  relationship_surge_count: number;
  bucket_count: number;
  event_count: number;
  relationship_count: number;
  evidence_count: number;
  total_count: number;
  peak_z_score: number;
}

export interface TemporalAnomalyView {
  investigation_id: string;
  case_name: string;
  effective_marking: Marking;
  marking_ceiling?: Marking | null;
  as_of?: string | null;
  known_at?: string | null;
  bucket: TemporalAnomalyBucket;
  window: number;
  z_threshold: number;
  min_events: number;
  max_anomalies: number;
  entity_id?: string | null;
  entity_kinds: string[];
  provenances: string[];
  window_start: string;
  window_end: string;
  buckets: TemporalAnomalySeriesBucket[];
  anomalies: TemporalAnomaly[];
  summary: TemporalAnomalySummary;
  available_entity_kinds: string[];
  truncated: boolean;
  passive_only: boolean;
  zero_writeback: boolean;
  tlp_enforced: boolean;
}

export type IdentifierKind =
  | "email"
  | "domain"
  | "ip"
  | "handle"
  | "phone"
  | "hash"
  | "uri"
  | "alias";
export type IdentifierCollisionRisk = "critical" | "high" | "medium" | "low";

export interface IdentifierCorrelationQuery {
  kinds?: string;
  entity_kinds?: string;
  provenance?: string;
  shared_only?: boolean;
  min_entities?: number;
  q?: string;
  as_of?: string;
  known_at?: string;
  marking_ceiling?: Marking;
  max_marking?: Marking;
  limit?: number;
}

export interface IdentifierProvenanceMix {
  collected: number;
  external: number;
  analyst: number;
  analytical: number;
  agent: number;
}

export interface IdentifierSighting {
  entity_id: string;
  entity_name: string;
  entity_kind: string;
  field: string;
  raw_value: string;
  provenance: string;
  provenance_badge: string;
  confidence: string;
}

export interface IdentifierCluster {
  cluster_id: string;
  kind: IdentifierKind;
  normalized_value: string;
  raw_variants: string[];
  entity_count: number;
  sighting_count: number;
  collision_risk: IdentifierCollisionRisk;
  provenance_mix: IdentifierProvenanceMix;
  source_fields: string[];
  sightings: IdentifierSighting[];
}

export interface IdentifierSharedValue {
  kind: IdentifierKind;
  normalized_value: string;
  cluster_id: string;
}

export interface EntityCollisionPair {
  pair_id: string;
  left_entity_id: string;
  right_entity_id: string;
  left_entity_name: string;
  right_entity_name: string;
  left_entity_kind: string;
  right_entity_kind: string;
  shared_identifiers: IdentifierSharedValue[];
  collision_score: number;
  same_kind_merge_candidate: boolean;
  link_kind: string;
}

export interface IdentifierCountRow {
  key: string;
  count: number;
}

export interface IdentifierCorrelationSummary {
  total_unique_identifiers: number;
  shared_identifier_count: number;
  collision_pair_count: number;
  high_critical_collision_count: number;
  by_kind: IdentifierCountRow[];
  by_provenance: IdentifierCountRow[];
  provenance_mix: IdentifierProvenanceMix;
}

export interface IdentifierCorrelationView {
  investigation_id: string;
  case_name: string;
  effective_marking: Marking;
  marking_ceiling?: Marking | null;
  as_of?: string | null;
  known_at?: string | null;
  kinds: string[];
  entity_kinds: string[];
  provenances: string[];
  shared_only: boolean;
  min_entities: number;
  q?: string | null;
  limit: number;
  clusters: IdentifierCluster[];
  collision_pairs: EntityCollisionPair[];
  summary: IdentifierCorrelationSummary;
  available_entity_kinds: string[];
  truncated: boolean;
  passive_only: boolean;
  zero_writeback: boolean;
  tlp_enforced: boolean;
  never_auto_merge: boolean;
}

export type BlindSpotCategory =
  | "single_source"
  | "ai_reliance"
  | "collector_gap"
  | "temporal_gap"
  | "graph_isolation"
  | "hypothesis_gap";

export type BlindSpotSeverity = "critical" | "high" | "medium" | "low";

export type BlindSpotPosture = "resilient" | "watch" | "fragile" | "critical";

export type BlindSpotTargetStudio =
  | "playbooks"
  | "collectors"
  | "ach"
  | "evidenceVault"
  | "assertionConflicts"
  | "dossier360"
  | "releaseReadiness";

export interface BlindSpotStudioQuery {
  categories?: string;
  severities?: string;
  stale_days?: number;
  as_of?: string;
  known_at?: string;
  marking_ceiling?: Marking;
  max_marking?: Marking;
  limit?: number;
}

export interface BlindSpotProvenanceMix {
  collected: number;
  external: number;
  analyst: number;
  analytical: number;
  agent: number;
}

export interface BlindSpotFinding {
  finding_id: string;
  category: BlindSpotCategory;
  severity: BlindSpotSeverity;
  score: number;
  title: string;
  explanation: string;
  remediation: string;
  target_studio: BlindSpotTargetStudio;
  entity_ids: string[];
  evidence_ids: string[];
  provenance_mix: BlindSpotProvenanceMix;
}

export interface BlindSpotCategoryScore {
  category: BlindSpotCategory;
  score: number;
  finding_count: number;
}

export interface BlindSpotSeverityCounts {
  critical: number;
  high: number;
  medium: number;
  low: number;
}

export interface BlindSpotCategoryCounts {
  single_source: number;
  ai_reliance: number;
  collector_gap: number;
  temporal_gap: number;
  graph_isolation: number;
  hypothesis_gap: number;
}

export interface CollectorCoverageCell {
  entity_kind: string;
  collector: string;
  eligible_entities: number;
  covered_entities: number;
  coverage_pct: number;
}

export interface BlindSpotStudioView {
  investigation_id: string;
  case_name: string;
  effective_marking: Marking;
  marking_ceiling?: Marking | null;
  as_of?: string | null;
  known_at?: string | null;
  stale_days: number;
  reference_time: string;
  categories: string[];
  severities: string[];
  limit: number;
  resilience_score: number;
  posture: BlindSpotPosture;
  category_scores: BlindSpotCategoryScore[];
  findings_by_severity: BlindSpotSeverityCounts;
  findings_by_category: BlindSpotCategoryCounts;
  collector_matrix: CollectorCoverageCell[];
  blind_spots: BlindSpotFinding[];
  truncated: boolean;
  passive_only: boolean;
  zero_writeback: boolean;
  tlp_enforced: boolean;
}
