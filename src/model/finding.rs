//! Claims recorded against a case.
//!
//! A finding cites the sources that support it. Collected diagnostics, conclusions you write,
//! and inferences you accept from an agent are all findings; [`Provenance`] tells them apart.
//! [`Finding::is_unsupported`] is true when `source_ids` is empty.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::admiralty::AdmiraltyRating;
use super::common::{Confidence, Provenance, Timestamp};
use super::ids::{RefKind, ShortRef};
use super::marking::Marking;

/// A conclusion drawn from evidence. Findings cite the sources that support them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    pub id: Uuid,
    pub investigation_id: Uuid,
    pub seq: i64,
    pub page_id: Option<Uuid>,
    /// The claim itself, as one sentence.
    pub title: String,
    pub details: String,
    pub confidence: Confidence,
    /// Who asserted the claim. Collected diagnostics stay `collected`. A finding you add
    /// from the palette is `analyst`. Accepting an agent proposal keeps `agent`.
    pub provenance: Provenance,
    pub source_ids: Vec<Uuid>,
    /// Optional object-level TLP. Absent on older archives and SQLite rows (defaults unmarked).
    /// Effective release marking still restricts with the investigation marking and cited
    /// source/entity markings during marking-ceiling redaction.
    #[serde(default)]
    pub marking: Marking,
    /// Optional NATO Admiralty grade (`A1`‥`F6`). Absent on older archives and ungraded rows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub admiralty: Option<AdmiraltyRating>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Finding {
    pub fn short_ref(&self) -> ShortRef {
        ShortRef::new(RefKind::Finding, self.seq)
    }

    /// A finding without cited sources is a hypothesis, not evidence.
    pub fn is_unsupported(&self) -> bool {
        self.source_ids.is_empty()
    }
}
