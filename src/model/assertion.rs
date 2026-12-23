//! Per-property assertions with provenance and supersede history.
//!
//! [`Entity::fields`] remains the deterministic current projection. Each key/value written
//! through storage is also recorded as a [`PropertyAssertion`] so competing provenances survive
//! merge and can power later conflict detection.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::common::{Confidence, Provenance, Timestamp, now};

/// One asserted value for an entity property, optionally superseded by a later assertion.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PropertyAssertion {
    pub id: Uuid,
    pub investigation_id: Uuid,
    pub entity_id: Uuid,
    pub key: String,
    /// Exact string fidelity with [`crate::model::Fields`] values.
    pub value: String,
    pub provenance: Provenance,
    pub confidence: Confidence,
    #[serde(default)]
    pub source_id: Option<Uuid>,
    #[serde(default)]
    pub asserted_by: String,
    pub asserted_at: Timestamp,
    #[serde(default)]
    pub superseded_at: Option<Timestamp>,
    #[serde(default)]
    pub superseded_by: Option<Uuid>,
}

impl PropertyAssertion {
    pub fn is_active(&self) -> bool {
        self.superseded_at.is_none()
    }
}

/// Input for appending (or idempotently reusing) a property assertion.
#[derive(Clone, Debug, PartialEq)]
pub struct NewPropertyAssertion {
    pub entity_id: Uuid,
    pub key: String,
    pub value: String,
    pub provenance: Provenance,
    pub confidence: Confidence,
    pub source_id: Option<Uuid>,
    pub asserted_by: String,
    pub asserted_at: Option<Timestamp>,
}

impl NewPropertyAssertion {
    pub fn new(
        entity_id: Uuid,
        key: impl Into<String>,
        value: impl Into<String>,
        provenance: Provenance,
    ) -> Self {
        Self {
            entity_id,
            key: key.into(),
            value: value.into(),
            provenance,
            confidence: Confidence::Unknown,
            source_id: None,
            asserted_by: String::new(),
            asserted_at: None,
        }
    }

    pub fn with_confidence(mut self, confidence: Confidence) -> Self {
        self.confidence = confidence;
        self
    }

    pub fn with_source(mut self, source_id: Option<Uuid>) -> Self {
        self.source_id = source_id;
        self
    }

    pub fn with_asserted_by(mut self, asserted_by: impl Into<String>) -> Self {
        self.asserted_by = asserted_by.into();
        self
    }

    pub fn with_asserted_at(mut self, asserted_at: Timestamp) -> Self {
        self.asserted_at = Some(asserted_at);
        self
    }

    pub fn asserted_at_or_now(&self) -> Timestamp {
        self.asserted_at.unwrap_or_else(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_assertion_defaults_are_stable() {
        let entity_id = Uuid::nil();
        let actual =
            NewPropertyAssertion::new(entity_id, "registrar", "Example", Provenance::Collected);
        assert_eq!(actual.entity_id, entity_id);
        assert_eq!(actual.key, "registrar");
        assert_eq!(actual.value, "Example");
        assert_eq!(actual.provenance, Provenance::Collected);
        assert_eq!(actual.confidence, Confidence::Unknown);
        assert!(actual.source_id.is_none());
        assert!(actual.asserted_by.is_empty());
        assert!(actual.asserted_at.is_none());
    }

    #[test]
    fn active_means_not_superseded() {
        let stamp = now();
        let mut assertion = PropertyAssertion {
            id: Uuid::new_v4(),
            investigation_id: Uuid::new_v4(),
            entity_id: Uuid::new_v4(),
            key: "asn".into(),
            value: "AS64500".into(),
            provenance: Provenance::Collected,
            confidence: Confidence::High,
            source_id: None,
            asserted_by: String::new(),
            asserted_at: stamp,
            superseded_at: None,
            superseded_by: None,
        };
        assert!(assertion.is_active());
        assertion.superseded_at = Some(stamp);
        assertion.superseded_by = Some(Uuid::new_v4());
        assert!(!assertion.is_active());
    }
}
