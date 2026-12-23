//! Competing hypotheses and Analysis of Competing Hypotheses (ACH) scoring.
//!
//! Pure domain logic: no SQLite I/O. Storage, CLI, API, and reports call [`ach_matrix`].

use std::collections::HashMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::common::{Provenance, Timestamp};
use super::ids::{RefKind, ShortRef};
use super::marking::Marking;

/// Lifecycle of a competing hypothesis.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HypothesisStatus {
    Open,
    Supported,
    Refuted,
    Archived,
}

impl HypothesisStatus {
    pub const ALL: [HypothesisStatus; 4] = [
        HypothesisStatus::Open,
        HypothesisStatus::Supported,
        HypothesisStatus::Refuted,
        HypothesisStatus::Archived,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            HypothesisStatus::Open => "open",
            HypothesisStatus::Supported => "supported",
            HypothesisStatus::Refuted => "refuted",
            HypothesisStatus::Archived => "archived",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            HypothesisStatus::Open => "Open",
            HypothesisStatus::Supported => "Supported",
            HypothesisStatus::Refuted => "Refuted",
            HypothesisStatus::Archived => "Archived",
        }
    }

    /// Strict parse for storage and CLI boundaries. Unknown values are an error.
    pub fn require(value: &str) -> Result<HypothesisStatus, HypothesisStatusError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "open" => Ok(HypothesisStatus::Open),
            "supported" => Ok(HypothesisStatus::Supported),
            "refuted" => Ok(HypothesisStatus::Refuted),
            "archived" => Ok(HypothesisStatus::Archived),
            other => Err(HypothesisStatusError(other.to_string())),
        }
    }
}

impl fmt::Display for HypothesisStatus {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// An unrecognised hypothesis status at a trust boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HypothesisStatusError(pub String);

impl fmt::Display for HypothesisStatusError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "unknown hypothesis status {:?}; use open, supported, refuted, or archived",
            self.0
        )
    }
}

impl std::error::Error for HypothesisStatusError {}

/// Kind of evidence linked into the ACH matrix.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceKind {
    Source,
    Finding,
    Entity,
    Event,
    Note,
}

impl EvidenceKind {
    pub const ALL: [EvidenceKind; 5] = [
        EvidenceKind::Source,
        EvidenceKind::Finding,
        EvidenceKind::Entity,
        EvidenceKind::Event,
        EvidenceKind::Note,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            EvidenceKind::Source => "source",
            EvidenceKind::Finding => "finding",
            EvidenceKind::Entity => "entity",
            EvidenceKind::Event => "event",
            EvidenceKind::Note => "note",
        }
    }

    /// Strict parse for storage and CLI boundaries.
    pub fn require(value: &str) -> Result<EvidenceKind, EvidenceKindError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "source" | "sources" | "s" => Ok(EvidenceKind::Source),
            "finding" | "findings" | "f" => Ok(EvidenceKind::Finding),
            "entity" | "entities" | "e" => Ok(EvidenceKind::Entity),
            "event" | "events" | "c" => Ok(EvidenceKind::Event),
            "note" | "notes" | "n" => Ok(EvidenceKind::Note),
            other => Err(EvidenceKindError(other.to_string())),
        }
    }
}

impl fmt::Display for EvidenceKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// An unrecognised evidence kind at a trust boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceKindError(pub String);

impl fmt::Display for EvidenceKindError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "unknown evidence kind {:?}; use source, finding, entity, event, or note",
            self.0
        )
    }
}

impl std::error::Error for EvidenceKindError {}

/// How a piece of evidence relates to a hypothesis.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceStance {
    Supports,
    Refutes,
    Neutral,
}

impl EvidenceStance {
    pub const ALL: [EvidenceStance; 3] = [
        EvidenceStance::Supports,
        EvidenceStance::Refutes,
        EvidenceStance::Neutral,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            EvidenceStance::Supports => "supports",
            EvidenceStance::Refutes => "refutes",
            EvidenceStance::Neutral => "neutral",
        }
    }

    pub fn require(value: &str) -> Result<EvidenceStance, EvidenceStanceError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "supports" | "support" | "+" => Ok(EvidenceStance::Supports),
            "refutes" | "refute" | "-" => Ok(EvidenceStance::Refutes),
            "neutral" | "n/a" | "na" | "0" => Ok(EvidenceStance::Neutral),
            other => Err(EvidenceStanceError(other.to_string())),
        }
    }

    pub fn is_non_neutral(self) -> bool {
        !matches!(self, EvidenceStance::Neutral)
    }
}

impl fmt::Display for EvidenceStance {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// An unrecognised evidence stance at a trust boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceStanceError(pub String);

impl fmt::Display for EvidenceStanceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "unknown evidence stance {:?}; use supports, refutes, or neutral",
            self.0
        )
    }
}

impl std::error::Error for EvidenceStanceError {}

/// Relative weight of an evidence link in ACH scoring.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceWeight {
    Low,
    #[default]
    Medium,
    High,
}

impl EvidenceWeight {
    pub const ALL: [EvidenceWeight; 3] = [
        EvidenceWeight::Low,
        EvidenceWeight::Medium,
        EvidenceWeight::High,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            EvidenceWeight::Low => "low",
            EvidenceWeight::Medium => "medium",
            EvidenceWeight::High => "high",
        }
    }

    /// Numeric weight used by inconsistency and support scores (Heuer ACH).
    pub fn score(self) -> u32 {
        match self {
            EvidenceWeight::Low => 1,
            EvidenceWeight::Medium => 2,
            EvidenceWeight::High => 3,
        }
    }

    pub fn require(value: &str) -> Result<EvidenceWeight, EvidenceWeightError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "low" | "1" => Ok(EvidenceWeight::Low),
            "medium" | "moderate" | "2" => Ok(EvidenceWeight::Medium),
            "high" | "3" => Ok(EvidenceWeight::High),
            other => Err(EvidenceWeightError(other.to_string())),
        }
    }
}

impl fmt::Display for EvidenceWeight {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// An unrecognised evidence weight at a trust boundary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceWeightError(pub String);

impl fmt::Display for EvidenceWeightError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "unknown evidence weight {:?}; use low, medium, or high",
            self.0
        )
    }
}

impl std::error::Error for EvidenceWeightError {}

/// One competing hypothesis in an investigation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hypothesis {
    pub id: Uuid,
    pub investigation_id: Uuid,
    pub seq: i64,
    pub title: String,
    #[serde(default)]
    pub statement: String,
    pub status: HypothesisStatus,
    #[serde(default)]
    pub marking: Marking,
    pub provenance: Provenance,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Hypothesis {
    pub fn short_ref(&self) -> ShortRef {
        ShortRef::new(RefKind::Hypothesis, self.seq)
    }
}

/// A link from a hypothesis to a piece of evidence with ACH stance and weight.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HypothesisEvidence {
    pub id: Uuid,
    pub investigation_id: Uuid,
    pub hypothesis_id: Uuid,
    pub evidence_kind: EvidenceKind,
    pub evidence_id: Uuid,
    pub stance: EvidenceStance,
    #[serde(default)]
    pub weight: EvidenceWeight,
    #[serde(default)]
    pub rationale: String,
    pub provenance: Provenance,
    pub created_at: Timestamp,
}

/// One hypothesis row in a computed ACH matrix.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AchHypothesisRow {
    pub hypothesis_id: Uuid,
    pub seq: i64,
    pub title: String,
    pub status: HypothesisStatus,
    pub supports_count: u32,
    pub refutes_count: u32,
    pub neutral_count: u32,
    /// Weighted sum of refuting evidence. Heuer ranks fewest inconsistencies first.
    pub inconsistency_score: u32,
    /// Weighted sum of supporting evidence (tie-break after inconsistency).
    pub support_score: u32,
    /// 1-based rank after deterministic sort.
    pub rank: u32,
}

/// One evidence item's diagnosticity across competing hypotheses.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AchEvidenceRow {
    pub evidence_kind: EvidenceKind,
    pub evidence_id: Uuid,
    /// True when the item takes at least two distinct non-neutral stances across hypotheses
    /// (supports some while refuting others).
    pub diagnostic: bool,
    /// Product of weighted support and refute totals when diagnostic; otherwise 0.
    pub diagnosticity_score: u32,
    /// Per-hypothesis stance cells, ordered by hypothesis `seq` then `id`.
    pub cells: Vec<AchEvidenceCell>,
}

/// Stance of one evidence item against one hypothesis.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AchEvidenceCell {
    pub hypothesis_id: Uuid,
    pub stance: EvidenceStance,
    pub weight: EvidenceWeight,
}

/// Deterministic ACH matrix for reports, JSON, and tests.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AchMatrix {
    pub hypotheses: Vec<AchHypothesisRow>,
    pub evidence: Vec<AchEvidenceRow>,
}

/// Computes Heuer ACH ranking and evidence diagnosticity.
///
/// Ranking: ascending `inconsistency_score`, then descending `support_score`, then
/// ascending `seq`, then ascending `id`. Evidence rows are ordered by descending
/// `diagnosticity_score`, then `evidence_kind`, then `evidence_id`.
pub fn ach_matrix(hypotheses: &[Hypothesis], evidence: &[HypothesisEvidence]) -> AchMatrix {
    let mut hypo_rows: Vec<AchHypothesisRow> = hypotheses
        .iter()
        .map(|hypothesis| {
            let links: Vec<&HypothesisEvidence> = evidence
                .iter()
                .filter(|link| link.hypothesis_id == hypothesis.id)
                .collect();
            let mut supports_count = 0u32;
            let mut refutes_count = 0u32;
            let mut neutral_count = 0u32;
            let mut inconsistency_score = 0u32;
            let mut support_score = 0u32;
            for link in links {
                match link.stance {
                    EvidenceStance::Supports => {
                        supports_count += 1;
                        support_score += link.weight.score();
                    }
                    EvidenceStance::Refutes => {
                        refutes_count += 1;
                        inconsistency_score += link.weight.score();
                    }
                    EvidenceStance::Neutral => {
                        neutral_count += 1;
                    }
                }
            }
            AchHypothesisRow {
                hypothesis_id: hypothesis.id,
                seq: hypothesis.seq,
                title: hypothesis.title.clone(),
                status: hypothesis.status,
                supports_count,
                refutes_count,
                neutral_count,
                inconsistency_score,
                support_score,
                rank: 0,
            }
        })
        .collect();
    hypo_rows.sort_by(|left, right| {
        left.inconsistency_score
            .cmp(&right.inconsistency_score)
            .then_with(|| right.support_score.cmp(&left.support_score))
            .then_with(|| left.seq.cmp(&right.seq))
            .then_with(|| left.hypothesis_id.cmp(&right.hypothesis_id))
    });
    for (index, row) in hypo_rows.iter_mut().enumerate() {
        row.rank = (index + 1) as u32;
    }

    let hypo_order: HashMap<Uuid, (i64, Uuid)> = hypotheses
        .iter()
        .map(|hypothesis| (hypothesis.id, (hypothesis.seq, hypothesis.id)))
        .collect();

    let mut by_evidence: HashMap<(EvidenceKind, Uuid), Vec<&HypothesisEvidence>> = HashMap::new();
    for link in evidence {
        by_evidence
            .entry((link.evidence_kind, link.evidence_id))
            .or_default()
            .push(link);
    }

    let mut evidence_rows: Vec<AchEvidenceRow> = by_evidence
        .into_iter()
        .map(|((evidence_kind, evidence_id), links)| {
            let mut cells: Vec<AchEvidenceCell> = links
                .iter()
                .map(|link| AchEvidenceCell {
                    hypothesis_id: link.hypothesis_id,
                    stance: link.stance,
                    weight: link.weight,
                })
                .collect();
            cells.sort_by(|left, right| {
                let left_key = hypo_order
                    .get(&left.hypothesis_id)
                    .copied()
                    .unwrap_or((i64::MAX, left.hypothesis_id));
                let right_key = hypo_order
                    .get(&right.hypothesis_id)
                    .copied()
                    .unwrap_or((i64::MAX, right.hypothesis_id));
                left_key.cmp(&right_key)
            });
            let mut support_weight = 0u32;
            let mut refute_weight = 0u32;
            let mut saw_support = false;
            let mut saw_refute = false;
            for cell in &cells {
                match cell.stance {
                    EvidenceStance::Supports => {
                        saw_support = true;
                        support_weight += cell.weight.score();
                    }
                    EvidenceStance::Refutes => {
                        saw_refute = true;
                        refute_weight += cell.weight.score();
                    }
                    EvidenceStance::Neutral => {}
                }
            }
            let diagnostic = saw_support && saw_refute;
            let diagnosticity_score = if diagnostic {
                support_weight.saturating_mul(refute_weight)
            } else {
                0
            };
            AchEvidenceRow {
                evidence_kind,
                evidence_id,
                diagnostic,
                diagnosticity_score,
                cells,
            }
        })
        .collect();
    evidence_rows.sort_by(|left, right| {
        right
            .diagnosticity_score
            .cmp(&left.diagnosticity_score)
            .then_with(|| left.evidence_kind.cmp(&right.evidence_kind))
            .then_with(|| left.evidence_id.cmp(&right.evidence_id))
    });

    AchMatrix {
        hypotheses: hypo_rows,
        evidence: evidence_rows,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::now;

    fn hypothesis(id: u128, seq: i64, title: &str) -> Hypothesis {
        let stamp = now();
        Hypothesis {
            id: Uuid::from_u128(id),
            investigation_id: Uuid::from_u128(1),
            seq,
            title: title.into(),
            statement: String::new(),
            status: HypothesisStatus::Open,
            marking: Marking::Unmarked,
            provenance: Provenance::Analyst,
            created_at: stamp,
            updated_at: stamp,
        }
    }

    fn link(
        id: u128,
        hypothesis_id: u128,
        evidence_id: u128,
        stance: EvidenceStance,
        weight: EvidenceWeight,
    ) -> HypothesisEvidence {
        HypothesisEvidence {
            id: Uuid::from_u128(id),
            investigation_id: Uuid::from_u128(1),
            hypothesis_id: Uuid::from_u128(hypothesis_id),
            evidence_kind: EvidenceKind::Source,
            evidence_id: Uuid::from_u128(evidence_id),
            stance,
            weight,
            rationale: String::new(),
            provenance: Provenance::Analyst,
            created_at: now(),
        }
    }

    #[test]
    fn status_and_weight_reject_unknown_values() {
        assert!(HypothesisStatus::require("maybe").is_err());
        assert!(EvidenceKind::require("artifact").is_err());
        assert!(EvidenceStance::require("maybe").is_err());
        assert!(EvidenceWeight::require("extreme").is_err());
        assert_eq!(
            HypothesisStatus::require("OPEN").expect("open"),
            HypothesisStatus::Open
        );
        assert_eq!(EvidenceWeight::Low.score(), 1);
        assert_eq!(EvidenceWeight::Medium.score(), 2);
        assert_eq!(EvidenceWeight::High.score(), 3);
    }

    #[test]
    fn ach_ranks_fewest_inconsistencies_first_then_support_then_seq() {
        let hypotheses = vec![
            hypothesis(10, 1, "H1 many refutes"),
            hypothesis(20, 2, "H2 few refutes low support"),
            hypothesis(30, 3, "H3 few refutes high support"),
            hypothesis(40, 4, "H4 few refutes high support later seq"),
        ];
        let evidence = vec![
            link(100, 10, 1, EvidenceStance::Refutes, EvidenceWeight::High),
            link(101, 10, 2, EvidenceStance::Refutes, EvidenceWeight::Medium),
            link(102, 20, 1, EvidenceStance::Refutes, EvidenceWeight::Low),
            link(103, 20, 3, EvidenceStance::Supports, EvidenceWeight::Low),
            link(104, 30, 1, EvidenceStance::Refutes, EvidenceWeight::Low),
            link(105, 30, 3, EvidenceStance::Supports, EvidenceWeight::High),
            link(106, 40, 1, EvidenceStance::Refutes, EvidenceWeight::Low),
            link(107, 40, 3, EvidenceStance::Supports, EvidenceWeight::High),
            link(108, 10, 4, EvidenceStance::Neutral, EvidenceWeight::High),
        ];
        let actual = ach_matrix(&hypotheses, &evidence);
        assert_eq!(actual.hypotheses[0].hypothesis_id, Uuid::from_u128(30));
        assert_eq!(actual.hypotheses[0].rank, 1);
        assert_eq!(actual.hypotheses[0].inconsistency_score, 1);
        assert_eq!(actual.hypotheses[0].support_score, 3);
        assert_eq!(actual.hypotheses[1].hypothesis_id, Uuid::from_u128(40));
        assert_eq!(actual.hypotheses[1].rank, 2);
        assert_eq!(actual.hypotheses[2].hypothesis_id, Uuid::from_u128(20));
        assert_eq!(actual.hypotheses[2].inconsistency_score, 1);
        assert_eq!(actual.hypotheses[2].support_score, 1);
        assert_eq!(actual.hypotheses[3].hypothesis_id, Uuid::from_u128(10));
        assert_eq!(actual.hypotheses[3].inconsistency_score, 5);
        assert_eq!(actual.hypotheses[3].neutral_count, 1);
        assert_eq!(actual.hypotheses[3].refutes_count, 2);
    }

    #[test]
    fn diagnosticity_requires_support_and_refute_across_hypotheses() {
        let hypotheses = vec![hypothesis(10, 1, "A"), hypothesis(20, 2, "B")];
        let evidence = vec![
            link(1, 10, 99, EvidenceStance::Supports, EvidenceWeight::High),
            link(2, 20, 99, EvidenceStance::Refutes, EvidenceWeight::Medium),
            link(3, 10, 88, EvidenceStance::Supports, EvidenceWeight::High),
            link(4, 20, 88, EvidenceStance::Supports, EvidenceWeight::Low),
            link(5, 10, 77, EvidenceStance::Neutral, EvidenceWeight::High),
        ];
        let actual = ach_matrix(&hypotheses, &evidence);
        assert_eq!(actual.evidence.len(), 3);
        let diagnostic = actual
            .evidence
            .iter()
            .find(|row| row.evidence_id == Uuid::from_u128(99))
            .expect("diagnostic item");
        assert!(diagnostic.diagnostic);
        assert_eq!(diagnostic.diagnosticity_score, 3 * 2);
        let same_stance = actual
            .evidence
            .iter()
            .find(|row| row.evidence_id == Uuid::from_u128(88))
            .expect("non-diagnostic");
        assert!(!same_stance.diagnostic);
        assert_eq!(same_stance.diagnosticity_score, 0);
        assert_eq!(actual.evidence[0].evidence_id, Uuid::from_u128(99));
    }
}
