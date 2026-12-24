//! Analytical workbench state: ACH, graph intelligence, OQL bar, and cross-case pivot.
//!
//! Heavy graph / pattern-of-life work is cached per investigation revision so terminal
//! redraws never recompute PageRank, communities, or cadence histograms.

use std::cell::RefCell;

use uuid::Uuid;

use crate::model::{
    AchEvidenceRow, AchHypothesisRow, AchMatrix, BridgesReport, CoOccurrenceOptions,
    CoOccurrenceReport, EvidenceKind, Marking, OqlMatch, PatternOfLifeOptions, PatternOfLifeReport,
    PivotLookupReport, PivotOptions, PivotReport, Provenance, SavedView, Workspace, ach_matrix,
};
use crate::query::{
    CentralityReportView, CommunityReportView, bridges_view, centrality_view, co_occurrence_view,
    communities_view, pattern_of_life_view, pivot_lookup_view, pivot_overlaps_view, run_oql_view,
};

use super::{App, Input, InspectorTab, Overlay, Pane, View};

/// Sub-pane inside [`View::Intel`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum IntelPane {
    #[default]
    Centrality,
    PatternOfLife,
    CoOccurrence,
}

impl IntelPane {
    pub const ALL: [IntelPane; 3] = [
        IntelPane::Centrality,
        IntelPane::PatternOfLife,
        IntelPane::CoOccurrence,
    ];

    pub fn label(self) -> &'static str {
        match self {
            IntelPane::Centrality => "Centrality",
            IntelPane::PatternOfLife => "Pattern-of-Life",
            IntelPane::CoOccurrence => "Co-Occurrence",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            IntelPane::Centrality => "u",
            IntelPane::PatternOfLife => "w",
            IntelPane::CoOccurrence => "d",
        }
    }

    pub fn next(self) -> Self {
        match self {
            IntelPane::Centrality => IntelPane::PatternOfLife,
            IntelPane::PatternOfLife => IntelPane::CoOccurrence,
            IntelPane::CoOccurrence => IntelPane::Centrality,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            IntelPane::Centrality => IntelPane::CoOccurrence,
            IntelPane::PatternOfLife => IntelPane::Centrality,
            IntelPane::CoOccurrence => IntelPane::PatternOfLife,
        }
    }
}

/// Which ACH board row is selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AchFocus {
    Hypothesis(usize),
    Evidence(usize),
}

/// Focus inside the OQL overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum OqlFocus {
    #[default]
    Query,
    Results,
    Saved,
}

/// Cached analytical snapshots keyed by investigation id + workspace revision.
#[derive(Clone, Debug)]
pub struct IntelCache {
    pub investigation_id: Uuid,
    pub revision: u64,
    pub ach: Option<AchMatrix>,
    pub centrality: Option<CentralityReportView>,
    pub communities: Option<CommunityReportView>,
    pub bridges: Option<BridgesReport>,
    pub pattern_of_life: Option<PatternOfLifeReport>,
    pub co_occurrence: Option<CoOccurrenceReport>,
}

impl IntelCache {
    fn empty(investigation_id: Uuid, revision: u64) -> Self {
        Self {
            investigation_id,
            revision,
            ach: None,
            centrality: None,
            communities: None,
            bridges: None,
            pattern_of_life: None,
            co_occurrence: None,
        }
    }
}

/// ACH board selection and scroll.
#[derive(Clone, Debug, Default)]
pub struct AchState {
    pub focus: Option<AchFocus>,
    pub selected: usize,
    pub scroll: u16,
}

/// Graph intelligence board state.
#[derive(Clone, Debug, Default)]
pub struct IntelState {
    pub pane: IntelPane,
    pub selected: usize,
    pub scroll: u16,
    pub return_view: Option<View>,
}

/// Cross-case pivot panel contents (read-only).
#[derive(Clone, Debug, Default)]
pub struct PivotState {
    pub selected: usize,
    pub scroll: u16,
    pub lookup: Option<PivotLookupReport>,
    pub overlaps: Option<PivotReport>,
    pub error: Option<String>,
    pub seed_value: Option<String>,
    pub seed_kind: Option<String>,
}

/// Interactive OQL bar + saved-views drawer.
#[derive(Clone, Debug)]
pub struct OqlState {
    pub query: Input,
    pub focus: OqlFocus,
    pub selected: usize,
    pub saved_selected: usize,
    pub error: Option<String>,
    pub matches: Vec<OqlMatch>,
    pub saved: Vec<SavedView>,
    pub drawer_open: bool,
}

impl Default for OqlState {
    fn default() -> Self {
        Self {
            query: Input::default(),
            focus: OqlFocus::Query,
            selected: 0,
            saved_selected: 0,
            error: None,
            matches: Vec::new(),
            saved: Vec::new(),
            drawer_open: false,
        }
    }
}

/// Bundle owned by [`App`] for analytical cut views and overlays.
#[derive(Clone, Debug, Default)]
pub struct WorkbenchIntel {
    pub ach: AchState,
    pub intel: IntelState,
    pub pivot: PivotState,
    pub oql: OqlState,
    cache: RefCell<Option<IntelCache>>,
}

impl WorkbenchIntel {
    pub fn clear_cache(&mut self) {
        self.cache.replace(None);
    }
}

/// One selectable ACH board row (hypothesis header or evidence line).
#[derive(Clone, Debug)]
pub enum AchBoardRow {
    Hypothesis {
        index: usize,
        row: AchHypothesisRow,
    },
    Evidence {
        index: usize,
        row: AchEvidenceRow,
        label: String,
        provenance: Option<Provenance>,
        admiralty: Option<String>,
    },
}

/// One selectable Intel board row.
#[derive(Clone, Debug)]
pub enum IntelBoardRow {
    Header(String),
    Entity {
        entity_id: Uuid,
        label: String,
        detail: String,
    },
    Metric(String),
    Lead {
        left_id: Uuid,
        right_id: Uuid,
        label: String,
        detail: String,
    },
    Empty(String),
}

impl App {
    pub(crate) fn bump_intel_cache_invalidation(&mut self) {
        self.intel.clear_cache();
    }

    fn intel_cache_key(&self) -> Option<(Uuid, u64)> {
        let workspace = self.workspace.as_ref()?;
        Some((workspace.id(), self.workspace_rev))
    }

    fn with_intel_cache_mut<T>(
        &self,
        build: impl FnOnce(&mut IntelCache, &Workspace) -> T,
    ) -> Option<T> {
        let (investigation_id, revision) = self.intel_cache_key()?;
        let workspace = self.workspace.as_ref()?;
        let mut slot = self.intel.cache.borrow_mut();
        let stale = slot.as_ref().is_none_or(|cache| {
            cache.investigation_id != investigation_id || cache.revision != revision
        });
        if stale {
            *slot = Some(IntelCache::empty(investigation_id, revision));
        }
        let cache = slot.as_mut()?;
        Some(build(cache, workspace))
    }

    pub fn ensure_ach_matrix(&self) -> Option<AchMatrix> {
        self.with_intel_cache_mut(|cache, workspace| {
            if cache.ach.is_none() {
                cache.ach = Some(ach_matrix(
                    &workspace.data.hypotheses,
                    &workspace.data.hypothesis_evidence,
                ));
            }
            cache.ach.clone()
        })
        .flatten()
    }

    pub fn ensure_centrality(&self) -> Option<CentralityReportView> {
        self.with_intel_cache_mut(|cache, workspace| {
            if cache.centrality.is_none() {
                cache.centrality = centrality_view(workspace, false, Some(25)).ok();
            }
            cache.centrality.clone()
        })
        .flatten()
    }

    pub fn ensure_communities(&self) -> Option<CommunityReportView> {
        self.with_intel_cache_mut(|cache, workspace| {
            if cache.communities.is_none() {
                cache.communities = Some(communities_view(workspace, Some(2)));
            }
            cache.communities.clone()
        })
        .flatten()
    }

    pub fn ensure_bridges(&self) -> Option<BridgesReport> {
        self.with_intel_cache_mut(|cache, workspace| {
            if cache.bridges.is_none() {
                cache.bridges = Some(bridges_view(workspace));
            }
            cache.bridges.clone()
        })
        .flatten()
    }

    pub fn ensure_pattern_of_life(&self) -> Option<PatternOfLifeReport> {
        self.with_intel_cache_mut(|cache, workspace| {
            if cache.pattern_of_life.is_none() {
                cache.pattern_of_life =
                    pattern_of_life_view(workspace, PatternOfLifeOptions::default()).ok();
            }
            cache.pattern_of_life.clone()
        })
        .flatten()
    }

    pub fn ensure_co_occurrence(&self) -> Option<CoOccurrenceReport> {
        self.with_intel_cache_mut(|cache, workspace| {
            if cache.co_occurrence.is_none() {
                cache.co_occurrence =
                    co_occurrence_view(workspace, CoOccurrenceOptions::default()).ok();
            }
            cache.co_occurrence.clone()
        })
        .flatten()
    }

    pub(crate) fn open_ach_view(&mut self) {
        if self.workspace.is_none() {
            self.status = "Open an investigation first.".into();
            return;
        }
        let _ = self.ensure_ach_matrix();
        self.intel.ach = AchState::default();
        self.switch_view(View::Ach);
        self.pane = Pane::Main;
        self.selected = 0;
        self.sync_ach_selection();
        self.status = "ACH matrix. j/k move. Enter inspects. Palette-only cut view.".into();
    }

    pub(crate) fn open_intel_view(&mut self) {
        if self.workspace.is_none() {
            self.status = "Open an investigation first.".into();
            return;
        }
        self.intel.intel.return_view = Some(self.view);
        self.intel.intel.pane = IntelPane::Centrality;
        self.intel.intel.selected = 0;
        self.intel.intel.scroll = 0;
        let _ = self.ensure_centrality();
        let _ = self.ensure_communities();
        let _ = self.ensure_bridges();
        self.switch_view(View::Intel);
        self.pane = Pane::Main;
        self.selected = 0;
        self.sync_intel_selection();
        self.status = format!(
            "Graph intelligence. {} centrality  {} PoL  {} co-occur  [ ] cycle.",
            IntelPane::Centrality.hint(),
            IntelPane::PatternOfLife.hint(),
            IntelPane::CoOccurrence.hint()
        );
    }

    pub(crate) fn set_intel_pane(&mut self, pane: IntelPane) {
        if self.view != View::Intel {
            self.open_intel_view();
        }
        self.intel.intel.pane = pane;
        self.selected = 0;
        self.intel.intel.selected = 0;
        match pane {
            IntelPane::Centrality => {
                let _ = self.ensure_centrality();
                let _ = self.ensure_communities();
                let _ = self.ensure_bridges();
            }
            IntelPane::PatternOfLife => {
                let _ = self.ensure_pattern_of_life();
            }
            IntelPane::CoOccurrence => {
                let _ = self.ensure_co_occurrence();
            }
        }
        self.sync_intel_selection();
        self.status = format!(
            "{} · Enter focuses Graph when a row has an entity.",
            pane.label()
        );
    }

    pub(crate) fn cycle_intel_pane(&mut self, delta: i32) {
        if self.view != View::Intel {
            return;
        }
        let pane = if delta < 0 {
            self.intel.intel.pane.prev()
        } else {
            self.intel.intel.pane.next()
        };
        self.set_intel_pane(pane);
    }

    pub(crate) fn open_oql_bar(&mut self) {
        let Some(workspace) = self.workspace.as_ref() else {
            self.status = "Open an investigation first.".into();
            return;
        };
        let investigation_id = workspace.id();
        let saved = self
            .store
            .list_saved_views(investigation_id)
            .unwrap_or_default();
        self.intel.oql = OqlState {
            saved,
            drawer_open: false,
            ..OqlState::default()
        };
        self.overlay = Overlay::Oql;
        self.status = "OQL. Type a query, Enter runs. Tab results/saved. Esc closes.".into();
    }

    pub(crate) fn run_oql_from_bar(&mut self) {
        let Overlay::Oql = &self.overlay else {
            return;
        };
        let query = self.intel.oql.query.value.clone();
        if query.trim().is_empty() {
            self.intel.oql.error = Some("Enter an OQL query.".into());
            self.intel.oql.matches.clear();
            self.mark_dirty();
            return;
        }
        let Some(workspace) = self.workspace.as_ref() else {
            self.intel.oql.error = Some("Open an investigation first.".into());
            return;
        };
        let ceiling = Some(workspace.data.investigation.marking);
        match run_oql_view(workspace, &query, None, None, ceiling) {
            Ok(matches) => {
                self.intel.oql.matches = matches;
                self.intel.oql.error = None;
                self.intel.oql.selected = 0;
                self.intel.oql.focus = if self.intel.oql.matches.is_empty() {
                    OqlFocus::Query
                } else {
                    OqlFocus::Results
                };
                self.status = format!("{} match(es).", self.intel.oql.matches.len());
            }
            Err(error) => {
                self.intel.oql.error = Some(error.to_string());
                self.intel.oql.matches.clear();
                self.intel.oql.focus = OqlFocus::Query;
                self.status = "OQL error — fix the query and press Enter.".into();
            }
        }
        self.mark_dirty();
    }

    pub(crate) fn load_saved_oql_view(&mut self) {
        let Some(view) = self
            .intel
            .oql
            .saved
            .get(self.intel.oql.saved_selected)
            .cloned()
        else {
            self.intel.oql.error = Some("No saved view selected.".into());
            return;
        };
        self.intel.oql.query = Input::new(view.query);
        self.intel.oql.focus = OqlFocus::Query;
        self.intel.oql.drawer_open = false;
        self.run_oql_from_bar();
    }

    pub(crate) fn open_pivot_panel(&mut self) {
        let Some(workspace) = self.workspace.as_ref() else {
            self.status = "Open an investigation first.".into();
            return;
        };
        let investigation_id = workspace.id();
        let ceiling = Some(workspace.data.investigation.marking);
        let (seed_value, seed_kind) = self
            .selected_pivot_seed()
            .map(|(value, kind)| (Some(value), Some(kind)))
            .unwrap_or((None, None));
        let mut pivot = PivotState {
            seed_value: seed_value.clone(),
            seed_kind: seed_kind.clone(),
            ..PivotState::default()
        };
        if let Some(value) = seed_value.as_deref() {
            match pivot_lookup_view(&self.store, value, seed_kind.as_deref(), ceiling) {
                Ok(report) => pivot.lookup = Some(report),
                Err(error) => pivot.error = Some(error.to_string()),
            }
        }
        let options = PivotOptions {
            max_marking: ceiling,
            limit: Some(40),
            ..PivotOptions::default()
        };
        match pivot_overlaps_view(
            &self.store,
            Some(investigation_id),
            None,
            Some(options.min_cases),
            options.limit,
            ceiling,
        ) {
            Ok(report) => pivot.overlaps = Some(report),
            Err(error) => {
                if pivot.error.is_none() {
                    pivot.error = Some(error.to_string());
                }
            }
        }
        // Marking ceiling: never surface above-ceiling cases. pivot_* already redact;
        // keep a defensive status so empty reports are explicit.
        if pivot.lookup.as_ref().is_some_and(|r| r.case_count == 0)
            && pivot
                .overlaps
                .as_ref()
                .is_some_and(|r| r.clusters.is_empty())
        {
            self.status = "Pivot: no visible overlaps under the active marking ceiling.".into();
        } else {
            self.status = "Cross-case pivot (read-only). Esc closes. Enter never writes.".into();
        }
        self.intel.pivot = pivot;
        self.overlay = Overlay::Pivot;
    }

    fn selected_pivot_seed(&self) -> Option<(String, String)> {
        let workspace = self.workspace.as_ref()?;
        let entity_id = self.entity_id.or_else(|| {
            workspace
                .data
                .pages
                .iter()
                .find(|page| Some(page.id) == self.page_id)
                .and_then(|page| page.entity_id)
        })?;
        let entity = workspace.entity(entity_id)?;
        Some((entity.value.clone(), entity.kind.as_str().to_string()))
    }

    pub fn ach_board_rows(&self) -> Vec<AchBoardRow> {
        let Some(matrix) = self.ensure_ach_matrix() else {
            return Vec::new();
        };
        let workspace = self.workspace.as_ref();
        let mut rows = Vec::new();
        for (index, row) in matrix.hypotheses.iter().enumerate() {
            rows.push(AchBoardRow::Hypothesis {
                index,
                row: row.clone(),
            });
        }
        for (index, row) in matrix.evidence.iter().enumerate() {
            let (label, provenance, admiralty) =
                self.ach_evidence_meta(workspace, row.evidence_kind, row.evidence_id);
            rows.push(AchBoardRow::Evidence {
                index,
                row: row.clone(),
                label,
                provenance,
                admiralty,
            });
        }
        rows
    }

    fn ach_evidence_meta(
        &self,
        workspace: Option<&Workspace>,
        kind: EvidenceKind,
        id: Uuid,
    ) -> (String, Option<Provenance>, Option<String>) {
        let Some(workspace) = workspace else {
            return (format!("{} {id}", kind.as_str()), None, None);
        };
        match kind {
            EvidenceKind::Source => workspace
                .data
                .sources
                .iter()
                .find(|source| source.id == id)
                .map(|source| {
                    (
                        source.title.clone(),
                        Some(source.provenance),
                        source.admiralty.map(|grade| grade.to_string()),
                    )
                })
                .unwrap_or_else(|| (format!("source {id}"), None, None)),
            EvidenceKind::Finding => workspace
                .data
                .findings
                .iter()
                .find(|finding| finding.id == id)
                .map(|finding| {
                    (
                        finding.title.clone(),
                        Some(finding.provenance),
                        finding.admiralty.map(|grade| grade.to_string()),
                    )
                })
                .unwrap_or_else(|| (format!("finding {id}"), None, None)),
            EvidenceKind::Entity => workspace
                .entity(id)
                .map(|entity| {
                    (
                        entity.display_name().to_string(),
                        Some(entity.provenance),
                        None,
                    )
                })
                .unwrap_or_else(|| (format!("entity {id}"), None, None)),
            EvidenceKind::Event => workspace
                .data
                .events
                .iter()
                .find(|event| event.id == id)
                .map(|event| {
                    let title = if event.title.trim().is_empty() {
                        format!("event {}", event.seq)
                    } else {
                        event.title.clone()
                    };
                    (title, Some(event.provenance), None)
                })
                .unwrap_or_else(|| (format!("event {id}"), None, None)),
            EvidenceKind::Note => workspace
                .data
                .notes
                .iter()
                .find(|note| note.id == id)
                .map(|note| (note.headline().to_string(), Some(note.provenance), None))
                .unwrap_or_else(|| (format!("note {id}"), None, None)),
        }
    }

    pub fn intel_board_rows(&self) -> Vec<IntelBoardRow> {
        match self.intel.intel.pane {
            IntelPane::Centrality => self.intel_centrality_rows(),
            IntelPane::PatternOfLife => self.intel_pattern_rows(),
            IntelPane::CoOccurrence => self.intel_cooccur_rows(),
        }
    }

    fn intel_centrality_rows(&self) -> Vec<IntelBoardRow> {
        let mut rows = Vec::new();
        let Some(centrality) = self.ensure_centrality() else {
            rows.push(IntelBoardRow::Empty(
                "No entities yet — collect to populate centrality.".into(),
            ));
            return rows;
        };
        if centrality.entities.is_empty() {
            rows.push(IntelBoardRow::Empty(
                "No entities yet — collect to populate centrality.".into(),
            ));
            return rows;
        }
        rows.push(IntelBoardRow::Header(format!(
            "PageRank / betweenness / k-core · {} entities · max-core {}",
            centrality.entity_count, centrality.max_core
        )));
        for entity in centrality.entities.iter().take(20) {
            let label = if entity.reference.is_empty() {
                entity.label.clone()
            } else {
                format!("{} {}", entity.reference, entity.label)
            };
            rows.push(IntelBoardRow::Entity {
                entity_id: entity.entity_id,
                label,
                detail: format!(
                    "PR={:.4}  B={:.4}  k={}  deg={}",
                    entity.pagerank, entity.betweenness, entity.core_number, entity.degree
                ),
            });
        }
        if let Some(communities) = self.ensure_communities() {
            rows.push(IntelBoardRow::Header(format!(
                "Communities · modularity={:.3} · {} clusters",
                communities.modularity,
                communities.communities.len()
            )));
            for community in communities.communities.iter().take(12) {
                let sample = community
                    .members
                    .iter()
                    .take(3)
                    .map(|member| {
                        if member.reference.is_empty() {
                            member.label.clone()
                        } else {
                            member.reference.clone()
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                let entity_id = community
                    .members
                    .first()
                    .map(|member| member.entity_id)
                    .unwrap_or(Uuid::nil());
                rows.push(IntelBoardRow::Entity {
                    entity_id,
                    label: format!("C{} size={}", community.id, community.members.len()),
                    detail: format!(
                        "int={} ext={}  {}",
                        community.internal_edges, community.external_edges, sample
                    ),
                });
            }
        }
        if let Some(bridges) = self.ensure_bridges() {
            rows.push(IntelBoardRow::Metric(format!(
                "Bridges {} · articulations {}",
                bridges.bridges.len(),
                bridges.articulation_points.len()
            )));
            for point in bridges.articulation_points.iter().take(8) {
                let label = self
                    .workspace
                    .as_ref()
                    .and_then(|workspace| {
                        workspace.entity(point.entity_id).map(|entity| {
                            workspace
                                .ref_of(entity.id)
                                .map(|reference| format!("{reference} {}", entity.display_name()))
                                .unwrap_or_else(|| entity.display_name().to_string())
                        })
                    })
                    .unwrap_or_else(|| point.entity_id.to_string());
                rows.push(IntelBoardRow::Entity {
                    entity_id: point.entity_id,
                    label,
                    detail: format!("articulation deg={}", point.degree),
                });
            }
        }
        rows
    }

    fn intel_pattern_rows(&self) -> Vec<IntelBoardRow> {
        let mut rows = Vec::new();
        let Some(report) = self.ensure_pattern_of_life() else {
            rows.push(IntelBoardRow::Empty(
                "No dated activity yet for pattern-of-life.".into(),
            ));
            return rows;
        };
        if report.observation_count == 0 {
            rows.push(IntelBoardRow::Empty(
                "No dated activity yet for pattern-of-life.".into(),
            ));
            return rows;
        }
        rows.push(IntelBoardRow::Header(format!(
            "24h UTC cadence · entropy={:.2} bits · {} observations",
            report.cadence_entropy_bits, report.observation_count
        )));
        rows.push(IntelBoardRow::Metric(sparkline_24(&report.hour_of_day)));
        if !report.peak_hours.is_empty() {
            let peaks = report
                .peak_hours
                .iter()
                .map(|hour| format!("{hour:02}h"))
                .collect::<Vec<_>>()
                .join(" ");
            rows.push(IntelBoardRow::Metric(format!("Peak hours (UTC): {peaks}")));
        }
        if report.quiet_gaps.is_empty() {
            rows.push(IntelBoardRow::Metric("Quiet gaps: none".into()));
        } else {
            rows.push(IntelBoardRow::Header(format!(
                "Quiet gaps ({})",
                report.quiet_gaps.len()
            )));
            for gap in report.quiet_gaps.iter().take(8) {
                rows.push(IntelBoardRow::Metric(format!(
                    "gap {}s  {} → {}",
                    gap.duration_secs, gap.start, gap.end
                )));
            }
        }
        if report.bursts.is_empty() {
            rows.push(IntelBoardRow::Metric("Burst alerts: none".into()));
        } else {
            rows.push(IntelBoardRow::Header(format!(
                "Burst alerts ({})",
                report.bursts.len()
            )));
            for burst in report.bursts.iter().take(8) {
                let entity = burst.entity_ids.first().copied().unwrap_or_else(Uuid::nil);
                let label = format!(
                    "burst z={:.2} count={} @ {}",
                    burst.z_score, burst.count, burst.bucket_start
                );
                if entity.is_nil() {
                    rows.push(IntelBoardRow::Metric(label));
                } else {
                    rows.push(IntelBoardRow::Entity {
                        entity_id: entity,
                        label,
                        detail: format!("{} entities in bucket", burst.entity_ids.len()),
                    });
                }
            }
        }
        rows.push(IntelBoardRow::Metric(
            "Analytical lead only — never writes the store.".into(),
        ));
        rows
    }

    fn intel_cooccur_rows(&self) -> Vec<IntelBoardRow> {
        let mut rows = Vec::new();
        let Some(report) = self.ensure_co_occurrence() else {
            rows.push(IntelBoardRow::Empty("No co-occurrence leads yet.".into()));
            return rows;
        };
        rows.push(IntelBoardRow::Header(format!(
            "Co-occurrence leads · window={}s · pairs={} · ANL only (never auto-link)",
            report.window_secs, report.pair_count
        )));
        if report.pairs.is_empty() {
            rows.push(IntelBoardRow::Empty(
                "No co-occurrence leads above the minimum count.".into(),
            ));
            return rows;
        }
        let workspace = self.workspace.as_ref();
        for pair in report.pairs.iter().take(25) {
            let left = entity_label(workspace, pair.entity_a);
            let right = entity_label(workspace, pair.entity_b);
            rows.push(IntelBoardRow::Lead {
                left_id: pair.entity_a,
                right_id: pair.entity_b,
                label: format!("{left}  ×  {right}"),
                detail: format!(
                    "count={}  jaccard={:.3}  Δmin={}s  ANL lead",
                    pair.co_occurrence_count, pair.jaccard, pair.min_delta_secs
                ),
            });
        }
        rows
    }

    pub(crate) fn sync_ach_selection(&mut self) {
        let rows = self.ach_board_rows();
        if rows.is_empty() {
            self.intel.ach.focus = None;
            self.selected = 0;
            return;
        }
        if self.selected >= rows.len() {
            self.selected = rows.len() - 1;
        }
        self.intel.ach.selected = self.selected;
        self.intel.ach.focus = Some(match &rows[self.selected] {
            AchBoardRow::Hypothesis { index, .. } => AchFocus::Hypothesis(*index),
            AchBoardRow::Evidence { index, .. } => AchFocus::Evidence(*index),
        });
        if let AchBoardRow::Evidence {
            row, provenance, ..
        } = &rows[self.selected]
        {
            match row.evidence_kind {
                EvidenceKind::Source => {
                    self.source_id = Some(row.evidence_id);
                    self.finding_id = None;
                    self.entity_id = None;
                }
                EvidenceKind::Finding => {
                    self.finding_id = Some(row.evidence_id);
                    self.source_id = None;
                    self.entity_id = None;
                }
                EvidenceKind::Entity => {
                    self.entity_id = Some(row.evidence_id);
                    self.source_id = None;
                    self.finding_id = None;
                }
                _ => {}
            }
            let _ = provenance;
            self.inspector_tab = InspectorTab::Sources;
        } else if let AchBoardRow::Hypothesis { row, .. } = &rows[self.selected] {
            self.entity_id = None;
            self.source_id = None;
            self.finding_id = None;
            let _ = row;
            self.inspector_tab = InspectorTab::Props;
        }
    }

    pub(crate) fn sync_intel_selection(&mut self) {
        let rows = self.intel_board_rows();
        if rows.is_empty() {
            self.selected = 0;
            self.intel.intel.selected = 0;
            return;
        }
        if self.selected >= rows.len() {
            self.selected = rows.len() - 1;
        }
        self.intel.intel.selected = self.selected;
        match &rows[self.selected] {
            IntelBoardRow::Entity { entity_id, .. } if !entity_id.is_nil() => {
                self.entity_id = Some(*entity_id);
            }
            IntelBoardRow::Lead { left_id, .. } => {
                self.entity_id = Some(*left_id);
            }
            _ => {}
        }
    }

    pub(crate) fn select_intel_row(&mut self) {
        let rows = self.intel_board_rows();
        let Some(row) = rows.get(self.selected) else {
            self.status = "Nothing to open.".into();
            return;
        };
        let entity_id = match row {
            IntelBoardRow::Entity { entity_id, .. } if !entity_id.is_nil() => Some(*entity_id),
            IntelBoardRow::Lead { left_id, .. } => Some(*left_id),
            _ => None,
        };
        let Some(entity_id) = entity_id else {
            self.status = "Highlight an entity row to focus Graph.".into();
            return;
        };
        self.entity_id = Some(entity_id);
        self.open_graph();
        self.status = "Focused Graph on the highlighted entity.".into();
    }

    pub(crate) fn select_ach_row(&mut self) {
        self.sync_ach_selection();
        self.pane = Pane::Detail;
        self.status = "ACH selection details in the Inspector.".into();
    }

    pub(crate) fn select_oql_result(&mut self) {
        let Some(hit) = self.intel.oql.matches.get(self.intel.oql.selected).cloned() else {
            self.status = "No OQL match selected.".into();
            return;
        };
        self.entity_id = Some(hit.entity_id);
        self.overlay = Overlay::None;
        self.open_graph();
        self.status = format!("Focused Graph on {}.", hit.label);
    }

    pub fn pivot_panel_lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if let Some(error) = &self.intel.pivot.error {
            lines.push(format!("Error: {error}"));
            return lines;
        }
        if let Some(value) = &self.intel.pivot.seed_value {
            let kind = self.intel.pivot.seed_kind.as_deref().unwrap_or("entity");
            lines.push(format!("Seed: {kind} {value}"));
        } else {
            lines.push("Seed: (case-wide overlaps)".into());
        }
        lines.push(String::new());
        if let Some(lookup) = &self.intel.pivot.lookup {
            lines.push(format!(
                "Lookup · {} case(s) under marking ceiling",
                lookup.case_count
            ));
            if lookup.occurrences.is_empty() {
                lines.push("  (no visible occurrences)".into());
            }
            for occurrence in lookup.occurrences.iter().take(20) {
                lines.push(format!(
                    "  {} · {} ({})",
                    occurrence.investigation_name, occurrence.entity_value, occurrence.entity_label
                ));
            }
            lines.push(String::new());
        }
        if let Some(overlaps) = &self.intel.pivot.overlaps {
            lines.push(format!(
                "Case overlaps · {} shared key(s)",
                overlaps.shared_keys
            ));
            if overlaps.clusters.is_empty() {
                lines.push("  (none under the active marking ceiling)".into());
            }
            for cluster in overlaps.clusters.iter().take(20) {
                lines.push(format!(
                    "  {} {} · {} cases",
                    cluster.kind.as_str(),
                    cluster.normalized_value,
                    cluster.case_count
                ));
                for occurrence in cluster.occurrences.iter().take(4) {
                    lines.push(format!(
                        "    · {} ({})",
                        occurrence.investigation_name, occurrence.entity_value
                    ));
                }
            }
        }
        lines
    }

    /// Active investigation marking used as the pivot / OQL ceiling.
    pub fn active_marking_ceiling(&self) -> Option<Marking> {
        self.workspace
            .as_ref()
            .map(|workspace| workspace.data.investigation.marking)
    }
}

fn entity_label(workspace: Option<&Workspace>, id: Uuid) -> String {
    workspace
        .and_then(|workspace| {
            workspace.entity(id).map(|entity| {
                workspace
                    .ref_of(entity.id)
                    .map(|reference| format!("{reference} {}", entity.display_name()))
                    .unwrap_or_else(|| entity.display_name().to_string())
            })
        })
        .unwrap_or_else(|| id.to_string())
}

fn sparkline_24(hours: &[u64; 24]) -> String {
    const BARS: &[char] = &[' ', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let max = hours.iter().copied().max().unwrap_or(0).max(1);
    let mut out = String::from("UTC ");
    for (hour, count) in hours.iter().enumerate() {
        let level = ((*count as f64 / max as f64) * (BARS.len() - 1) as f64).round() as usize;
        out.push(BARS[level.min(BARS.len() - 1)]);
        if hour == 11 {
            out.push(' ');
        }
    }
    out.push_str("  0…23h");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intel_pane_cycles_without_wrap_bugs() {
        assert_eq!(IntelPane::Centrality.next(), IntelPane::PatternOfLife);
        assert_eq!(IntelPane::CoOccurrence.next(), IntelPane::Centrality);
        assert_eq!(IntelPane::Centrality.prev(), IntelPane::CoOccurrence);
    }

    #[test]
    fn sparkline_handles_empty_and_peak() {
        let empty = [0u64; 24];
        let text = sparkline_24(&empty);
        assert!(text.contains("UTC"));
        let mut peak = [0u64; 24];
        peak[3] = 10;
        let text = sparkline_24(&peak);
        assert!(text.contains('█') || text.contains('▇'));
    }
}
