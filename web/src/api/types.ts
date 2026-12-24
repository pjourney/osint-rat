/** Types matching JSON shapes from `src/api/mod.rs` and domain serde. */

export type Provenance = "collected" | "external" | "analyst" | "agent";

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

export type AppView =
  | "workspace"
  | "ontology"
  | "graph"
  | "ach"
  | "oql"
  | "intel"
  | "governance"
  | "audit";

export type PathDirection = "undirected" | "directed";

export type TemporalAxis = "valid_time" | "transaction_time";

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
