//! Crate-level re-export of the typed Ontology Query Language parser and evaluator.
//!
//! The implementation lives in [`crate::model::oql`]. Callers and tests may use
//! [`parse`] as the stable entry point.

pub use crate::model::oql::{
    OqlEvalContext, OqlEvalError, OqlExpr, OqlMatch, OqlOrderDir, OqlOrderKey, OqlParseError,
    OqlPredicate, OqlQuery, SavedView, evaluate_oql, parse_oql, run_oql,
};

/// Parses an OQL source string into a typed query AST.
pub fn parse(source: &str) -> Result<OqlQuery, OqlParseError> {
    parse_oql(source)
}
