//! Store-wide portfolio analytics matrix.
//!
//! Pure view types and a deterministic builder. Callers load investigations, omit
//! cases whose marking exceeds the TLP ceiling, and run [`crate::model::redact_investigation`]
//! before handing snapshots to [`build_portfolio_matrix`]. This module never touches
//! SQLite or the network.
//!
//! Operational pressure is a transparent weighted sum:
//! `active_alerts * 5 + pending_proposals * 3 + resolution_candidates * 2 + 25` when the
//! SHA-256 audit chain is broken. Bands: `critical` when the score is ≥ 25 or the chain
//! is broken; `elevated` when the score is ≥ 10; otherwise `nominal`.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::agent::ProposalStatus;
use super::audit::verify_audit_chain;
use super::common::{Provenance, Timestamp};
use super::entity::EntityKind;
use super::marking::Marking;
use super::pivot::PivotKey;
use super::resolution::suggest_resolutions;
use super::watch::AlertStatus;
use super::workspace::InvestigationData;

/// Maximum shared-entity hotspots returned in the matrix view.
pub const PORTFOLIO_HOTSPOT_CAP: usize = 25;

/// Maximum entity kinds listed on an overlap cell.
pub const PORTFOLIO_TOP_SHARED_KINDS: usize = 5;

/// Weight applied to each active (open / acknowledged) watchlist alert.
pub const PRESSURE_ALERT_WEIGHT: u32 = 5;

/// Weight applied to each pending AI proposal.
pub const PRESSURE_PROPOSAL_WEIGHT: u32 = 3;

/// Weight applied to each unresolved resolution candidate.
pub const PRESSURE_RESOLUTION_WEIGHT: u32 = 2;

/// Penalty applied when the SHA-256 audit chain fails verification.
pub const PRESSURE_BROKEN_AUDIT_PENALTY: u32 = 25;

/// Score at or above which a case is `elevated` (unless already `critical`).
pub const PRESSURE_ELEVATED_THRESHOLD: u32 = 10;

/// Score at or above which a case is `critical`.
pub const PRESSURE_CRITICAL_THRESHOLD: u32 = 25;

/// Sort keys accepted by `GET /v1/portfolio/matrix?sort=`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PortfolioSort {
    #[default]
    Risk,
    Entities,
    Alerts,
    Proposals,
    Name,
}

impl PortfolioSort {
    /// Parses a sort key. Unknown values are rejected.
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "risk" => Ok(Self::Risk),
            "entities" => Ok(Self::Entities),
            "alerts" => Ok(Self::Alerts),
            "proposals" => Ok(Self::Proposals),
            "name" => Ok(Self::Name),
            other => Err(format!(
                "unknown sort {other:?}; expected risk, entities, alerts, proposals, or name"
            )),
        }
    }
}

/// One already-visible, already-redacted investigation plus its original audit verdict.
#[derive(Clone, Debug)]
pub struct PortfolioVisibleCase {
    /// Snapshot after marking-ceiling redaction.
    pub data: InvestigationData,
    /// SHA-256 chain verdict on the pre-redaction audit log (reseal must not hide tampering).
    pub audit_chain_ok: bool,
}

/// Store-wide portfolio analytics under an optional TLP ceiling.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PortfolioMatrixView {
    pub effective_marking: Option<String>,
    pub redacted_case_count: usize,
    pub totals: PortfolioTotals,
    pub tlp_distribution: Vec<PortfolioTlpBucket>,
    pub cases: Vec<PortfolioCaseRow>,
    pub overlap_matrix: Vec<PortfolioOverlapCell>,
    pub shared_hotspots: Vec<PortfolioSharedHotspot>,
}

/// Aggregated counts across TLP-visible cases (post-redaction).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortfolioTotals {
    pub visible_cases: usize,
    pub total_entities: usize,
    pub total_links: usize,
    pub total_evidence: usize,
    pub total_pending_proposals: usize,
    pub total_active_alerts: usize,
    pub total_resolution_candidates: usize,
    pub shared_entity_bridges: usize,
    pub audit_chains_valid: usize,
    pub audit_chains_broken: usize,
}

/// Cases and entities grouped by investigation marking, lowest TLP first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortfolioTlpBucket {
    pub marking: String,
    pub case_count: usize,
    pub entity_count: usize,
}

/// Provenance mix of visible entities in one case.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortfolioProvenanceMix {
    pub collected: usize,
    pub extracted: usize,
    pub analyst: usize,
    pub ai: usize,
}

/// One row in the operations matrix.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PortfolioCaseRow {
    pub case_id: Uuid,
    pub case_name: String,
    pub marking: String,
    pub updated_at: Timestamp,
    pub entities: usize,
    pub links: usize,
    pub evidence: usize,
    pub hypotheses: usize,
    pub pending_proposals: usize,
    pub active_alerts: usize,
    pub resolution_candidates: usize,
    pub provenance_mix: PortfolioProvenanceMix,
    pub audit_chain_ok: bool,
    pub audit_entry_count: usize,
    pub pressure_score: u32,
    pub pressure_band: String,
}

/// Pairwise cross-case overlap on post-redaction canonical entity keys.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PortfolioOverlapCell {
    pub case_a_id: Uuid,
    pub case_b_id: Uuid,
    pub shared_entity_count: usize,
    pub jaccard_score: f64,
    pub top_shared_kinds: Vec<String>,
}

/// Cross-case bridge entity appearing in two or more visible cases.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PortfolioSharedHotspot {
    pub kind: String,
    pub value: String,
    pub case_count: usize,
    pub case_ids: Vec<Uuid>,
}

/// Deterministic operational pressure score and band.
pub fn pressure_score_and_band(
    active_alerts: usize,
    pending_proposals: usize,
    resolution_candidates: usize,
    audit_chain_ok: bool,
) -> (u32, &'static str) {
    let mut score = (active_alerts as u32).saturating_mul(PRESSURE_ALERT_WEIGHT)
        + (pending_proposals as u32).saturating_mul(PRESSURE_PROPOSAL_WEIGHT)
        + (resolution_candidates as u32).saturating_mul(PRESSURE_RESOLUTION_WEIGHT);
    if !audit_chain_ok {
        score = score.saturating_add(PRESSURE_BROKEN_AUDIT_PENALTY);
    }
    let band = if !audit_chain_ok || score >= PRESSURE_CRITICAL_THRESHOLD {
        "critical"
    } else if score >= PRESSURE_ELEVATED_THRESHOLD {
        "elevated"
    } else {
        "nominal"
    };
    (score, band)
}

/// Builds the portfolio matrix from already-visible, already-redacted cases.
///
/// `query` filters `cases` by case-insensitive name substring. Totals, TLP distribution,
/// overlap, and hotspots always cover the full TLP-visible set so a name filter cannot
/// hide store-wide posture. `sort` reorders the (possibly filtered) `cases` list.
pub fn build_portfolio_matrix(
    visible: &[PortfolioVisibleCase],
    redacted_case_count: usize,
    effective_marking: Option<Marking>,
    query: Option<&str>,
    sort: PortfolioSort,
) -> PortfolioMatrixView {
    let mut rows: Vec<PortfolioCaseRow> = visible.iter().map(case_row).collect();
    let totals = compute_totals(visible, &rows);
    let tlp_distribution = compute_tlp_distribution(&rows);
    let overlap_matrix = compute_overlap_matrix(visible);
    let shared_hotspots = compute_shared_hotspots(visible);
    if let Some(needle) = query.map(str::trim).filter(|value| !value.is_empty()) {
        let lowered = needle.to_ascii_lowercase();
        rows.retain(|row| row.case_name.to_ascii_lowercase().contains(&lowered));
    }
    sort_case_rows(&mut rows, sort);
    PortfolioMatrixView {
        effective_marking: effective_marking.map(|marking| marking.as_str().to_string()),
        redacted_case_count,
        totals,
        tlp_distribution,
        cases: rows,
        overlap_matrix,
        shared_hotspots,
    }
}

fn case_row(visible: &PortfolioVisibleCase) -> PortfolioCaseRow {
    let data = &visible.data;
    let pending_proposals = data
        .proposals
        .iter()
        .filter(|proposal| proposal.status == ProposalStatus::Pending)
        .count();
    let active_alerts = data
        .alerts
        .iter()
        .filter(|alert| matches!(alert.status, AlertStatus::Open | AlertStatus::Acknowledged))
        .count();
    let resolution_candidates = suggest_resolutions(data).len();
    let (pressure_score, pressure_band) = pressure_score_and_band(
        active_alerts,
        pending_proposals,
        resolution_candidates,
        visible.audit_chain_ok,
    );
    PortfolioCaseRow {
        case_id: data.investigation.id,
        case_name: data.investigation.name.clone(),
        marking: data.investigation.marking.as_str().to_string(),
        updated_at: data.investigation.updated_at,
        entities: data.entities.len(),
        links: data.relationships.len(),
        evidence: data.sources.len(),
        hypotheses: data.hypotheses.len(),
        pending_proposals,
        active_alerts,
        resolution_candidates,
        provenance_mix: provenance_mix(data),
        audit_chain_ok: visible.audit_chain_ok,
        audit_entry_count: data.audit.len(),
        pressure_score,
        pressure_band: pressure_band.to_string(),
    }
}

fn provenance_mix(data: &InvestigationData) -> PortfolioProvenanceMix {
    let mut mix = PortfolioProvenanceMix::default();
    for entity in &data.entities {
        match entity.provenance {
            Provenance::Collected => mix.collected += 1,
            Provenance::External => mix.extracted += 1,
            Provenance::Analyst | Provenance::Analytical => mix.analyst += 1,
            Provenance::Agent => mix.ai += 1,
        }
    }
    mix
}

fn compute_totals(visible: &[PortfolioVisibleCase], rows: &[PortfolioCaseRow]) -> PortfolioTotals {
    let mut totals = PortfolioTotals {
        visible_cases: rows.len(),
        total_entities: 0,
        total_links: 0,
        total_evidence: 0,
        total_pending_proposals: 0,
        total_active_alerts: 0,
        total_resolution_candidates: 0,
        shared_entity_bridges: 0,
        audit_chains_valid: 0,
        audit_chains_broken: 0,
    };
    for row in rows {
        totals.total_entities += row.entities;
        totals.total_links += row.links;
        totals.total_evidence += row.evidence;
        totals.total_pending_proposals += row.pending_proposals;
        totals.total_active_alerts += row.active_alerts;
        totals.total_resolution_candidates += row.resolution_candidates;
        if row.audit_chain_ok {
            totals.audit_chains_valid += 1;
        } else {
            totals.audit_chains_broken += 1;
        }
    }
    totals.shared_entity_bridges = count_shared_bridges(visible);
    totals
}

fn compute_tlp_distribution(rows: &[PortfolioCaseRow]) -> Vec<PortfolioTlpBucket> {
    let mut buckets: BTreeMap<u8, PortfolioTlpBucket> = BTreeMap::new();
    for row in rows {
        let marking = Marking::parse(&row.marking).unwrap_or(Marking::Unmarked);
        let entry = buckets
            .entry(marking.sensitivity_rank())
            .or_insert(PortfolioTlpBucket {
                marking: marking.as_str().to_string(),
                case_count: 0,
                entity_count: 0,
            });
        entry.case_count += 1;
        entry.entity_count += row.entities;
    }
    buckets.into_values().collect()
}

fn entity_keys(data: &InvestigationData) -> BTreeSet<PivotKey> {
    data.entities.iter().map(PivotKey::from_entity).collect()
}

fn compute_overlap_matrix(visible: &[PortfolioVisibleCase]) -> Vec<PortfolioOverlapCell> {
    let keyed: Vec<(Uuid, BTreeSet<PivotKey>)> = visible
        .iter()
        .map(|case| (case.data.investigation.id, entity_keys(&case.data)))
        .collect();
    let mut cells = Vec::with_capacity(keyed.len().saturating_mul(keyed.len()));
    for (case_a_id, keys_a) in &keyed {
        for (case_b_id, keys_b) in &keyed {
            let shared: Vec<&PivotKey> = keys_a.intersection(keys_b).collect();
            let union = keys_a.union(keys_b).count();
            let jaccard_score = if union == 0 {
                0.0
            } else {
                shared.len() as f64 / union as f64
            };
            cells.push(PortfolioOverlapCell {
                case_a_id: *case_a_id,
                case_b_id: *case_b_id,
                shared_entity_count: shared.len(),
                jaccard_score,
                top_shared_kinds: top_shared_kinds(&shared),
            });
        }
    }
    cells.sort_by_key(|cell| (cell.case_a_id, cell.case_b_id));
    cells
}

fn top_shared_kinds(shared: &[&PivotKey]) -> Vec<String> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for key in shared {
        *counts.entry(kind_key(&key.kind)).or_insert(0) += 1;
    }
    let mut ranked: Vec<(String, usize)> = counts.into_iter().collect();
    ranked.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
    ranked
        .into_iter()
        .take(PORTFOLIO_TOP_SHARED_KINDS)
        .map(|(kind, _)| kind)
        .collect()
}

fn count_shared_bridges(visible: &[PortfolioVisibleCase]) -> usize {
    hotspot_index(visible)
        .into_iter()
        .filter(|(_, case_ids)| case_ids.len() >= 2)
        .count()
}

fn compute_shared_hotspots(visible: &[PortfolioVisibleCase]) -> Vec<PortfolioSharedHotspot> {
    let mut hotspots: Vec<PortfolioSharedHotspot> = hotspot_index(visible)
        .into_iter()
        .filter(|(_, case_ids)| case_ids.len() >= 2)
        .map(|(key, case_ids)| PortfolioSharedHotspot {
            kind: kind_key(&key.kind),
            value: key.normalized_value,
            case_count: case_ids.len(),
            case_ids,
        })
        .collect();
    hotspots.sort_by(|left, right| {
        right
            .case_count
            .cmp(&left.case_count)
            .then_with(|| left.kind.cmp(&right.kind))
            .then_with(|| left.value.cmp(&right.value))
    });
    hotspots.truncate(PORTFOLIO_HOTSPOT_CAP);
    hotspots
}

fn hotspot_index(visible: &[PortfolioVisibleCase]) -> BTreeMap<PivotKey, Vec<Uuid>> {
    let mut index: BTreeMap<PivotKey, BTreeSet<Uuid>> = BTreeMap::new();
    for case in visible {
        let case_id = case.data.investigation.id;
        for key in entity_keys(&case.data) {
            index.entry(key).or_default().insert(case_id);
        }
    }
    index
        .into_iter()
        .map(|(key, ids)| {
            let mut case_ids: Vec<Uuid> = ids.into_iter().collect();
            case_ids.sort();
            (key, case_ids)
        })
        .collect()
}

fn kind_key(kind: &EntityKind) -> String {
    kind.as_str().to_string()
}

fn sort_case_rows(rows: &mut [PortfolioCaseRow], sort: PortfolioSort) {
    match sort {
        PortfolioSort::Risk => rows.sort_by(|left, right| {
            right
                .pressure_score
                .cmp(&left.pressure_score)
                .then_with(|| {
                    left.case_name
                        .to_ascii_lowercase()
                        .cmp(&right.case_name.to_ascii_lowercase())
                })
                .then_with(|| left.case_id.cmp(&right.case_id))
        }),
        PortfolioSort::Entities => rows.sort_by(|left, right| {
            right
                .entities
                .cmp(&left.entities)
                .then_with(|| {
                    left.case_name
                        .to_ascii_lowercase()
                        .cmp(&right.case_name.to_ascii_lowercase())
                })
                .then_with(|| left.case_id.cmp(&right.case_id))
        }),
        PortfolioSort::Alerts => rows.sort_by(|left, right| {
            right
                .active_alerts
                .cmp(&left.active_alerts)
                .then_with(|| {
                    left.case_name
                        .to_ascii_lowercase()
                        .cmp(&right.case_name.to_ascii_lowercase())
                })
                .then_with(|| left.case_id.cmp(&right.case_id))
        }),
        PortfolioSort::Proposals => rows.sort_by(|left, right| {
            right
                .pending_proposals
                .cmp(&left.pending_proposals)
                .then_with(|| {
                    left.case_name
                        .to_ascii_lowercase()
                        .cmp(&right.case_name.to_ascii_lowercase())
                })
                .then_with(|| left.case_id.cmp(&right.case_id))
        }),
        PortfolioSort::Name => rows.sort_by_key(|row| {
            (
                row.case_name.to_ascii_lowercase(),
                row.case_name.clone(),
                row.case_id,
            )
        }),
    }
}

/// Original-chain verification helper used by the query layer.
pub fn original_audit_chain_ok(data: &InvestigationData) -> bool {
    verify_audit_chain(&data.audit).valid
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::common::{Fields, now};
    use crate::model::entity::Entity;
    use crate::model::investigation::Investigation;
    use crate::model::workspace::InvestigationData;

    fn investigation(name: &str, marking: Marking) -> Investigation {
        let timestamp = now();
        Investigation {
            id: Uuid::new_v4(),
            name: name.into(),
            description: String::new(),
            tags: Vec::new(),
            marking,
            created_at: timestamp,
            updated_at: timestamp,
        }
    }

    fn entity(
        investigation_id: Uuid,
        seq: i64,
        kind: EntityKind,
        value: &str,
        provenance: Provenance,
    ) -> Entity {
        let timestamp = now();
        Entity {
            id: Uuid::new_v4(),
            investigation_id,
            seq,
            kind,
            value: value.into(),
            label: String::new(),
            notes: String::new(),
            provenance,
            fields: Fields::new(),
            source_ids: Vec::new(),
            created_at: timestamp,
            updated_at: timestamp,
        }
    }

    fn visible(
        name: &str,
        marking: Marking,
        values: &[(&str, Provenance)],
    ) -> PortfolioVisibleCase {
        let investigation = investigation(name, marking);
        let mut data = InvestigationData::empty(investigation.clone());
        for (index, (value, provenance)) in values.iter().enumerate() {
            data.entities.push(entity(
                investigation.id,
                (index as i64) + 1,
                EntityKind::Domain,
                value,
                *provenance,
            ));
        }
        PortfolioVisibleCase {
            data,
            audit_chain_ok: true,
        }
    }

    #[test]
    fn pressure_formula_is_deterministic_and_broken_audit_is_critical() {
        let (nominal, band) = pressure_score_and_band(0, 0, 0, true);
        assert_eq!(nominal, 0);
        assert_eq!(band, "nominal");
        let (elevated, band) = pressure_score_and_band(2, 0, 0, true);
        assert_eq!(elevated, 10);
        assert_eq!(band, "elevated");
        let (broken, band) = pressure_score_and_band(0, 0, 0, false);
        assert_eq!(broken, 25);
        assert_eq!(band, "critical");
    }

    #[test]
    fn overlap_jaccard_and_hotspots_use_canonical_keys() {
        let alpha = visible(
            "Alpha",
            Marking::TlpGreen,
            &[
                ("shared.example", Provenance::Collected),
                ("alpha-only.example", Provenance::Analyst),
            ],
        );
        let bravo = visible(
            "Bravo",
            Marking::TlpAmber,
            &[
                ("shared.example", Provenance::External),
                ("bravo-only.example", Provenance::Agent),
            ],
        );
        let view = build_portfolio_matrix(&[alpha, bravo], 0, None, None, PortfolioSort::Name);
        assert_eq!(view.cases.len(), 2);
        assert_eq!(view.totals.shared_entity_bridges, 1);
        assert_eq!(view.shared_hotspots.len(), 1);
        assert_eq!(view.shared_hotspots[0].value, "shared.example");
        assert_eq!(view.shared_hotspots[0].case_count, 2);
        let pair = view
            .overlap_matrix
            .iter()
            .find(|cell| cell.case_a_id != cell.case_b_id)
            .expect("cross pair");
        assert_eq!(pair.shared_entity_count, 1);
        assert!((pair.jaccard_score - (1.0 / 3.0)).abs() < 1e-12);
        assert_eq!(pair.top_shared_kinds, vec!["domain".to_string()]);
        let diagonal = view
            .overlap_matrix
            .iter()
            .find(|cell| cell.case_a_id == cell.case_b_id)
            .expect("diagonal");
        assert_eq!(diagonal.shared_entity_count, 2);
        assert!((diagonal.jaccard_score - 1.0).abs() < 1e-12);
    }

    #[test]
    fn query_filters_cases_without_changing_store_wide_totals() {
        let alpha = visible(
            "Alpha Green",
            Marking::TlpGreen,
            &[("a.example", Provenance::Collected)],
        );
        let bravo = visible(
            "Bravo Amber",
            Marking::TlpAmber,
            &[("b.example", Provenance::Collected)],
        );
        let view = build_portfolio_matrix(
            &[alpha, bravo],
            1,
            Some(Marking::TlpAmber),
            Some("alpha"),
            PortfolioSort::Name,
        );
        assert_eq!(view.redacted_case_count, 1);
        assert_eq!(view.effective_marking.as_deref(), Some("tlp:amber"));
        assert_eq!(view.cases.len(), 1);
        assert_eq!(view.cases[0].case_name, "Alpha Green");
        assert_eq!(view.totals.visible_cases, 2);
        assert_eq!(view.overlap_matrix.len(), 4);
    }

    #[test]
    fn tlp_distribution_is_ordered_lowest_to_highest() {
        let red = visible(
            "Red",
            Marking::TlpRed,
            &[("r.example", Provenance::Collected)],
        );
        let green = visible(
            "Green",
            Marking::TlpGreen,
            &[("g.example", Provenance::Collected)],
        );
        let view = build_portfolio_matrix(&[red, green], 0, None, None, PortfolioSort::Name);
        let markings: Vec<&str> = view
            .tlp_distribution
            .iter()
            .map(|bucket| bucket.marking.as_str())
            .collect();
        assert_eq!(markings, vec!["tlp:green", "tlp:red"]);
    }

    #[test]
    fn sort_risk_orders_by_pressure_then_name() {
        let mut low = visible("Zulu", Marking::TlpGreen, &[]);
        let mut high = visible("Alpha", Marking::TlpGreen, &[]);
        high.audit_chain_ok = false;
        low.audit_chain_ok = true;
        let view = build_portfolio_matrix(&[low, high], 0, None, None, PortfolioSort::Risk);
        assert_eq!(view.cases[0].case_name, "Alpha");
        assert_eq!(view.cases[0].pressure_band, "critical");
        assert_eq!(view.cases[1].pressure_band, "nominal");
    }

    #[test]
    fn parse_sort_rejects_unknown_keys() {
        assert_eq!(
            PortfolioSort::parse("risk").expect("risk"),
            PortfolioSort::Risk
        );
        assert!(PortfolioSort::parse("nope").is_err());
    }
}
