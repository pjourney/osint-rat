//! Typed Ontology Query Language (OQL): pure lexer, parser, and evaluator.
//!
//! No SQLite I/O. Callers must apply [`super::temporal::snapshot_as_of`] and
//! [`super::redaction::redact_investigation`] **before** evaluation so redacted
//! neighbors cannot leak through `degree` or `within N hops`.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::fmt;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::admiralty::AdmiraltyRating;
use super::assertion::PropertyAssertion;
use super::common::{Provenance, Timestamp};
use super::entity::{Entity, EntityKind};
use super::marking::Marking;
use super::relationship::normalize_relationship_kind;
use super::workspace::InvestigationData;

/// Maximum boolean nesting depth (parentheses / NOT / AND / OR trees).
pub const MAX_DEPTH: usize = 32;

/// Inclusive hop bound for `within N hops of …` (1..=6).
pub const MIN_HOPS: u32 = 1;
/// Inclusive hop bound for `within N hops of …`.
pub const MAX_HOPS: u32 = 6;

/// A named, persisted OQL query scoped to one investigation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedView {
    pub id: Uuid,
    pub investigation_id: Uuid,
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    pub query: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_max_marking: Option<Marking>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Sort key after boolean filtering.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OqlOrderKey {
    Label,
    Kind,
    Degree,
    CreatedAt,
}

impl OqlOrderKey {
    pub fn as_str(self) -> &'static str {
        match self {
            OqlOrderKey::Label => "label",
            OqlOrderKey::Kind => "kind",
            OqlOrderKey::Degree => "degree",
            OqlOrderKey::CreatedAt => "created_at",
        }
    }
}

/// Ascending or descending order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OqlOrderDir {
    Asc,
    Desc,
}

impl OqlOrderDir {
    pub fn as_str(self) -> &'static str {
        match self {
            OqlOrderDir::Asc => "asc",
            OqlOrderDir::Desc => "desc",
        }
    }
}

/// Parsed OQL query: boolean expression plus optional order/limit.
#[derive(Clone, Debug, PartialEq)]
pub struct OqlQuery {
    pub expression: OqlExpr,
    pub order_by: Option<(OqlOrderKey, OqlOrderDir)>,
    pub limit: Option<usize>,
}

/// Boolean expression tree.
#[derive(Clone, Debug, PartialEq)]
pub enum OqlExpr {
    Predicate(OqlPredicate),
    Not(Box<OqlExpr>),
    And(Box<OqlExpr>, Box<OqlExpr>),
    Or(Box<OqlExpr>, Box<OqlExpr>),
}

/// Leaf predicate over a visible entity.
#[derive(Clone, Debug, PartialEq)]
pub enum OqlPredicate {
    KindEq(EntityKind),
    KindIn(Vec<EntityKind>),
    LabelEq(String),
    LabelContains(String),
    ProvenanceEq(Provenance),
    ProvenanceIn(Vec<Provenance>),
    MarkingEq(Marking),
    MarkingLe(Marking),
    Tag(String),
    PropEq(String, String),
    PropContains(String, String),
    HasProp(String),
    AdmiraltyGe(AdmiraltyRating),
    DegreeEq(usize),
    DegreeGe(usize),
    DegreeLe(usize),
    HasRel(String),
    WithinHops { hops: u32, anchor: String },
}

/// Parse failure with a byte offset into the source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OqlParseError {
    pub offset: usize,
    pub message: String,
}

impl fmt::Display for OqlParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "OQL parse error at byte {}: {}",
            self.offset, self.message
        )
    }
}

impl std::error::Error for OqlParseError {}

/// Evaluation failure (missing/ambiguous anchor, etc.).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OqlEvalError {
    pub message: String,
}

impl fmt::Display for OqlEvalError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for OqlEvalError {}

/// Optional evaluation context (transaction-time for property assertions).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OqlEvalContext {
    pub known_at: Option<Timestamp>,
}

/// One matching entity after ORDER BY / LIMIT.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OqlMatch {
    pub entity_id: Uuid,
    pub kind: String,
    pub value: String,
    pub label: String,
    pub degree: usize,
    pub created_at: Timestamp,
}

/// Lexer token.
#[derive(Clone, Debug, PartialEq)]
enum Token {
    Ident(String),
    StringLit(String),
    Number(u64),
    Eq,
    Tilde,
    Le,
    Ge,
    LParen,
    RParen,
    Comma,
    Dot,
}

struct Lexer<'a> {
    source: &'a str,
    bytes: &'a [u8],
    index: usize,
}

impl<'a> Lexer<'a> {
    fn new(source: &'a str) -> Self {
        Self {
            source,
            bytes: source.as_bytes(),
            index: 0,
        }
    }

    fn peek_byte(&self) -> Option<u8> {
        self.bytes.get(self.index).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let byte = self.peek_byte()?;
        self.index += 1;
        Some(byte)
    }

    fn skip_ws(&mut self) {
        while let Some(byte) = self.peek_byte() {
            if byte.is_ascii_whitespace() {
                self.index += 1;
            } else {
                break;
            }
        }
    }

    fn next_token(&mut self) -> Result<Option<(usize, Token)>, OqlParseError> {
        self.skip_ws();
        let start = self.index;
        let Some(byte) = self.bump() else {
            return Ok(None);
        };
        let token = match byte {
            b'=' => Token::Eq,
            b'~' => Token::Tilde,
            b'(' => Token::LParen,
            b')' => Token::RParen,
            b',' => Token::Comma,
            b'.' => Token::Dot,
            b'<' => {
                if self.peek_byte() == Some(b'=') {
                    self.bump();
                    Token::Le
                } else {
                    return Err(OqlParseError {
                        offset: start,
                        message: "expected '<='".into(),
                    });
                }
            }
            b'>' => {
                if self.peek_byte() == Some(b'=') {
                    self.bump();
                    Token::Ge
                } else {
                    return Err(OqlParseError {
                        offset: start,
                        message: "expected '>='".into(),
                    });
                }
            }
            b'"' => Token::StringLit(self.read_string(start)?),
            b'0'..=b'9' => {
                self.index = start;
                Token::Number(self.read_number(start)?)
            }
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => {
                self.index = start;
                Token::Ident(self.read_ident())
            }
            _ => {
                return Err(OqlParseError {
                    offset: start,
                    message: format!("unexpected character {:?}", byte as char),
                });
            }
        };
        Ok(Some((start, token)))
    }

    fn read_string(&mut self, start: usize) -> Result<String, OqlParseError> {
        let mut out = String::new();
        loop {
            let Some(byte) = self.bump() else {
                return Err(OqlParseError {
                    offset: start,
                    message: "unterminated string literal".into(),
                });
            };
            match byte {
                b'"' => return Ok(out),
                b'\\' => {
                    let Some(escaped) = self.bump() else {
                        return Err(OqlParseError {
                            offset: start,
                            message: "unterminated string escape".into(),
                        });
                    };
                    match escaped {
                        b'"' | b'\\' => out.push(escaped as char),
                        b'n' => out.push('\n'),
                        b't' => out.push('\t'),
                        other => {
                            return Err(OqlParseError {
                                offset: self.index.saturating_sub(1),
                                message: format!("unknown string escape {:?}", other as char),
                            });
                        }
                    }
                }
                other => out.push(other as char),
            }
        }
    }

    fn read_number(&mut self, start: usize) -> Result<u64, OqlParseError> {
        let mut value: u64 = 0;
        let mut digits = 0usize;
        while let Some(byte) = self.peek_byte() {
            if !byte.is_ascii_digit() {
                break;
            }
            self.bump();
            digits += 1;
            let digit = u64::from(byte - b'0');
            value = value
                .checked_mul(10)
                .and_then(|scaled| scaled.checked_add(digit))
                .ok_or_else(|| OqlParseError {
                    offset: start,
                    message: "integer overflow".into(),
                })?;
        }
        if digits == 0 {
            return Err(OqlParseError {
                offset: start,
                message: "expected integer".into(),
            });
        }
        Ok(value)
    }

    fn read_ident(&mut self) -> String {
        let start = self.index;
        while let Some(byte) = self.peek_byte() {
            if byte.is_ascii_alphanumeric() || byte == b'_' || byte == b':' || byte == b'+' {
                self.bump();
            } else {
                break;
            }
        }
        self.source[start..self.index].to_string()
    }
}

struct Parser<'a> {
    lexer: Lexer<'a>,
    current: Option<(usize, Token)>,
}

impl<'a> Parser<'a> {
    fn new(source: &'a str) -> Result<Self, OqlParseError> {
        let mut parser = Self {
            lexer: Lexer::new(source),
            current: None,
        };
        parser.advance()?;
        Ok(parser)
    }

    fn advance(&mut self) -> Result<(), OqlParseError> {
        self.current = self.lexer.next_token()?;
        Ok(())
    }

    fn peek(&self) -> Option<&(usize, Token)> {
        self.current.as_ref()
    }

    fn offset(&self) -> usize {
        self.current
            .as_ref()
            .map(|(offset, _)| *offset)
            .unwrap_or(self.lexer.index)
    }

    fn error(&self, message: impl Into<String>) -> OqlParseError {
        OqlParseError {
            offset: self.offset(),
            message: message.into(),
        }
    }

    fn parse_query(mut self) -> Result<OqlQuery, OqlParseError> {
        if self.current.is_none() {
            return Err(self.error("empty query"));
        }
        let expression = self.parse_or(0)?;
        let mut order_by = None;
        let mut limit = None;
        if self.is_keyword("ORDER") {
            self.advance()?;
            if !self.is_keyword("BY") {
                return Err(self.error("expected BY after ORDER"));
            }
            self.advance()?;
            let key = self.parse_order_key()?;
            let dir = if self.is_keyword("ASC") {
                self.advance()?;
                OqlOrderDir::Asc
            } else if self.is_keyword("DESC") {
                self.advance()?;
                OqlOrderDir::Desc
            } else {
                OqlOrderDir::Asc
            };
            order_by = Some((key, dir));
        }
        if self.is_keyword("LIMIT") {
            self.advance()?;
            let (offset, token) = self
                .current
                .clone()
                .ok_or_else(|| self.error("expected positive integer after LIMIT"))?;
            let Token::Number(value) = token else {
                return Err(OqlParseError {
                    offset,
                    message: "expected positive integer after LIMIT".into(),
                });
            };
            if value == 0 {
                return Err(OqlParseError {
                    offset,
                    message: "LIMIT must be a positive integer".into(),
                });
            }
            let limit_usize = usize::try_from(value).map_err(|_| OqlParseError {
                offset,
                message: "LIMIT is too large".into(),
            })?;
            self.advance()?;
            limit = Some(limit_usize);
        }
        if self.current.is_some() {
            return Err(self.error("unexpected trailing input"));
        }
        Ok(OqlQuery {
            expression,
            order_by,
            limit,
        })
    }

    fn parse_order_key(&mut self) -> Result<OqlOrderKey, OqlParseError> {
        let (offset, token) = self
            .current
            .clone()
            .ok_or_else(|| self.error("expected ORDER BY key"))?;
        let Token::Ident(name) = token else {
            return Err(OqlParseError {
                offset,
                message: "expected ORDER BY key (label, kind, degree, created_at)".into(),
            });
        };
        let key = match name.to_ascii_lowercase().as_str() {
            "label" => OqlOrderKey::Label,
            "kind" => OqlOrderKey::Kind,
            "degree" => OqlOrderKey::Degree,
            "created_at" => OqlOrderKey::CreatedAt,
            _ => {
                return Err(OqlParseError {
                    offset,
                    message: format!(
                        "unknown ORDER BY key {name:?}; use label, kind, degree, or created_at"
                    ),
                });
            }
        };
        self.advance()?;
        Ok(key)
    }

    fn parse_or(&mut self, depth: usize) -> Result<OqlExpr, OqlParseError> {
        self.ensure_depth(depth)?;
        let mut left = self.parse_and(depth + 1)?;
        while self.is_keyword("OR") {
            self.advance()?;
            let right = self.parse_and(depth + 1)?;
            left = OqlExpr::Or(Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_and(&mut self, depth: usize) -> Result<OqlExpr, OqlParseError> {
        self.ensure_depth(depth)?;
        let mut left = self.parse_not(depth + 1)?;
        while self.is_keyword("AND") {
            self.advance()?;
            let right = self.parse_not(depth + 1)?;
            left = OqlExpr::And(Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn parse_not(&mut self, depth: usize) -> Result<OqlExpr, OqlParseError> {
        self.ensure_depth(depth)?;
        if self.is_keyword("NOT") {
            self.advance()?;
            let inner = self.parse_not(depth + 1)?;
            return Ok(OqlExpr::Not(Box::new(inner)));
        }
        self.parse_primary(depth + 1)
    }

    fn parse_primary(&mut self, depth: usize) -> Result<OqlExpr, OqlParseError> {
        self.ensure_depth(depth)?;
        if matches!(self.peek().map(|(_, token)| token), Some(Token::LParen)) {
            self.advance()?;
            let inner = self.parse_or(depth + 1)?;
            if !matches!(self.peek().map(|(_, token)| token), Some(Token::RParen)) {
                return Err(self.error("expected ')'"));
            }
            self.advance()?;
            return Ok(inner);
        }
        Ok(OqlExpr::Predicate(self.parse_predicate()?))
    }

    fn ensure_depth(&self, depth: usize) -> Result<(), OqlParseError> {
        if depth > MAX_DEPTH {
            return Err(self.error(format!(
                "expression nesting exceeds MAX_DEPTH ({MAX_DEPTH})"
            )));
        }
        Ok(())
    }

    fn parse_predicate(&mut self) -> Result<OqlPredicate, OqlParseError> {
        if self.is_keyword("HAS") {
            return self.parse_has();
        }
        if self.is_keyword("WITHIN") {
            return self.parse_within();
        }
        let (offset, token) = self
            .current
            .clone()
            .ok_or_else(|| self.error("expected predicate"))?;
        let Token::Ident(name) = token else {
            return Err(OqlParseError {
                offset,
                message: "expected predicate name".into(),
            });
        };
        let lower = name.to_ascii_lowercase();
        self.advance()?;
        match lower.as_str() {
            "kind" => self.parse_kind_predicate(),
            "label" => self.parse_label_predicate(),
            "provenance" => self.parse_provenance_predicate(),
            "marking" => self.parse_marking_predicate(),
            "tag" => self.parse_tag_predicate(),
            "prop" => self.parse_prop_predicate(),
            "admiralty" => self.parse_admiralty_predicate(),
            "degree" => self.parse_degree_predicate(),
            other => Err(OqlParseError {
                offset,
                message: format!("unknown predicate {other:?}"),
            }),
        }
    }

    fn parse_kind_predicate(&mut self) -> Result<OqlPredicate, OqlParseError> {
        if self.is_keyword("IN") {
            self.advance()?;
            let kinds = self.parse_paren_list(|parser| parser.parse_entity_kind())?;
            return Ok(OqlPredicate::KindIn(kinds));
        }
        self.expect_eq()?;
        Ok(OqlPredicate::KindEq(self.parse_entity_kind()?))
    }

    fn parse_label_predicate(&mut self) -> Result<OqlPredicate, OqlParseError> {
        if matches!(self.peek().map(|(_, token)| token), Some(Token::Tilde)) {
            self.advance()?;
            return Ok(OqlPredicate::LabelContains(self.parse_string()?));
        }
        self.expect_eq()?;
        Ok(OqlPredicate::LabelEq(self.parse_string()?))
    }

    fn parse_provenance_predicate(&mut self) -> Result<OqlPredicate, OqlParseError> {
        if self.is_keyword("IN") {
            self.advance()?;
            let values = self.parse_paren_list(|parser| parser.parse_provenance())?;
            return Ok(OqlPredicate::ProvenanceIn(values));
        }
        self.expect_eq()?;
        Ok(OqlPredicate::ProvenanceEq(self.parse_provenance()?))
    }

    fn parse_marking_predicate(&mut self) -> Result<OqlPredicate, OqlParseError> {
        if matches!(self.peek().map(|(_, token)| token), Some(Token::Le)) {
            self.advance()?;
            return Ok(OqlPredicate::MarkingLe(self.parse_marking()?));
        }
        self.expect_eq()?;
        Ok(OqlPredicate::MarkingEq(self.parse_marking()?))
    }

    fn parse_tag_predicate(&mut self) -> Result<OqlPredicate, OqlParseError> {
        self.expect_eq()?;
        Ok(OqlPredicate::Tag(self.parse_string()?))
    }

    fn parse_prop_predicate(&mut self) -> Result<OqlPredicate, OqlParseError> {
        if !matches!(self.peek().map(|(_, token)| token), Some(Token::Dot)) {
            return Err(self.error("expected '.' after prop"));
        }
        self.advance()?;
        let key = self.parse_prop_key()?;
        if matches!(self.peek().map(|(_, token)| token), Some(Token::Tilde)) {
            self.advance()?;
            return Ok(OqlPredicate::PropContains(key, self.parse_string()?));
        }
        if matches!(self.peek().map(|(_, token)| token), Some(Token::Eq)) {
            self.advance()?;
            return Ok(OqlPredicate::PropEq(key, self.parse_string()?));
        }
        Err(self.error("expected '=' or '~' after prop.<key>"))
    }

    fn parse_has(&mut self) -> Result<OqlPredicate, OqlParseError> {
        self.advance()?; // HAS
        if self.is_keyword("PROP") {
            self.advance()?;
            if !matches!(self.peek().map(|(_, token)| token), Some(Token::Dot)) {
                return Err(self.error("expected '.' after prop"));
            }
            self.advance()?;
            let key = self.parse_prop_key()?;
            return Ok(OqlPredicate::HasProp(key));
        }
        if self.is_keyword("REL") {
            self.advance()?;
            let kind = self.parse_rel_kind()?;
            return Ok(OqlPredicate::HasRel(kind));
        }
        Err(self.error("expected PROP or REL after HAS"))
    }

    fn parse_admiralty_predicate(&mut self) -> Result<OqlPredicate, OqlParseError> {
        if !matches!(self.peek().map(|(_, token)| token), Some(Token::Ge)) {
            return Err(self.error("expected '>=' after admiralty"));
        }
        self.advance()?;
        Ok(OqlPredicate::AdmiraltyGe(self.parse_admiralty()?))
    }

    fn parse_degree_predicate(&mut self) -> Result<OqlPredicate, OqlParseError> {
        let (offset, token) = self
            .current
            .clone()
            .ok_or_else(|| self.error("expected comparison after degree"))?;
        match token {
            Token::Eq => {
                self.advance()?;
                Ok(OqlPredicate::DegreeEq(self.parse_usize()?))
            }
            Token::Ge => {
                self.advance()?;
                Ok(OqlPredicate::DegreeGe(self.parse_usize()?))
            }
            Token::Le => {
                self.advance()?;
                Ok(OqlPredicate::DegreeLe(self.parse_usize()?))
            }
            _ => Err(OqlParseError {
                offset,
                message: "expected '=', '>=', or '<=' after degree".into(),
            }),
        }
    }

    fn parse_within(&mut self) -> Result<OqlPredicate, OqlParseError> {
        self.advance()?; // WITHIN
        let hops = self.parse_u32()?;
        if !(MIN_HOPS..=MAX_HOPS).contains(&hops) {
            return Err(self.error(format!(
                "hop bound must be between {MIN_HOPS} and {MAX_HOPS}, got {hops}"
            )));
        }
        if !self.is_keyword("HOPS") {
            return Err(self.error("expected HOPS after hop count"));
        }
        self.advance()?;
        if !self.is_keyword("OF") {
            return Err(self.error("expected OF after HOPS"));
        }
        self.advance()?;
        let anchor = self.parse_string()?;
        Ok(OqlPredicate::WithinHops { hops, anchor })
    }

    fn parse_paren_list<T, F>(&mut self, mut parse_item: F) -> Result<Vec<T>, OqlParseError>
    where
        F: FnMut(&mut Self) -> Result<T, OqlParseError>,
    {
        if !matches!(self.peek().map(|(_, token)| token), Some(Token::LParen)) {
            return Err(self.error("expected '('"));
        }
        self.advance()?;
        let mut items = Vec::new();
        loop {
            items.push(parse_item(self)?);
            if matches!(self.peek().map(|(_, token)| token), Some(Token::Comma)) {
                self.advance()?;
                continue;
            }
            break;
        }
        if !matches!(self.peek().map(|(_, token)| token), Some(Token::RParen)) {
            return Err(self.error("expected ')'"));
        }
        self.advance()?;
        if items.is_empty() {
            return Err(self.error("expected at least one list item"));
        }
        Ok(items)
    }

    fn expect_eq(&mut self) -> Result<(), OqlParseError> {
        if !matches!(self.peek().map(|(_, token)| token), Some(Token::Eq)) {
            return Err(self.error("expected '='"));
        }
        self.advance()?;
        Ok(())
    }

    fn parse_string(&mut self) -> Result<String, OqlParseError> {
        let (offset, token) = self
            .current
            .clone()
            .ok_or_else(|| self.error("expected string literal"))?;
        let Token::StringLit(value) = token else {
            return Err(OqlParseError {
                offset,
                message: "expected string literal".into(),
            });
        };
        self.advance()?;
        Ok(value)
    }

    fn parse_entity_kind(&mut self) -> Result<EntityKind, OqlParseError> {
        let (offset, token) = self
            .current
            .clone()
            .ok_or_else(|| self.error("expected entity kind"))?;
        let name = match token {
            Token::Ident(name) => name,
            Token::StringLit(name) => name,
            _ => {
                return Err(OqlParseError {
                    offset,
                    message: "expected entity kind".into(),
                });
            }
        };
        let kind = EntityKind::parse_known(&name).ok_or_else(|| OqlParseError {
            offset,
            message: format!(
                "unknown entity kind {name:?}; use a built-in kind such as domain, ip, or email"
            ),
        })?;
        self.advance()?;
        Ok(kind)
    }

    fn parse_provenance(&mut self) -> Result<Provenance, OqlParseError> {
        let (offset, token) = self
            .current
            .clone()
            .ok_or_else(|| self.error("expected provenance"))?;
        let name = match token {
            Token::Ident(name) => name,
            Token::StringLit(name) => name,
            _ => {
                return Err(OqlParseError {
                    offset,
                    message: "expected provenance".into(),
                });
            }
        };
        let provenance = parse_provenance_token(&name).ok_or_else(|| OqlParseError {
            offset,
            message: format!(
                "unknown provenance {name:?}; use COL, EXT, ANL, AI (or collected, external, analyst, agent)"
            ),
        })?;
        self.advance()?;
        Ok(provenance)
    }

    fn parse_marking(&mut self) -> Result<Marking, OqlParseError> {
        let (offset, token) = self
            .current
            .clone()
            .ok_or_else(|| self.error("expected marking"))?;
        let name = match token {
            Token::Ident(name) => name,
            Token::StringLit(name) => name,
            _ => {
                return Err(OqlParseError {
                    offset,
                    message: "expected marking".into(),
                });
            }
        };
        let marking = Marking::parse(&name).map_err(|error| OqlParseError {
            offset,
            message: error.to_string(),
        })?;
        self.advance()?;
        Ok(marking)
    }

    fn parse_admiralty(&mut self) -> Result<AdmiraltyRating, OqlParseError> {
        let (offset, token) = self
            .current
            .clone()
            .ok_or_else(|| self.error("expected Admiralty grade A1..F6"))?;
        let name = match token {
            Token::Ident(name) => name,
            Token::StringLit(name) => name,
            _ => {
                return Err(OqlParseError {
                    offset,
                    message: "expected Admiralty grade A1..F6".into(),
                });
            }
        };
        let grade = AdmiraltyRating::parse(&name).map_err(|error| OqlParseError {
            offset,
            message: error.to_string(),
        })?;
        self.advance()?;
        Ok(grade)
    }

    fn parse_prop_key(&mut self) -> Result<String, OqlParseError> {
        let (offset, token) = self
            .current
            .clone()
            .ok_or_else(|| self.error("expected property key"))?;
        let Token::Ident(name) = token else {
            return Err(OqlParseError {
                offset,
                message: "expected property key identifier".into(),
            });
        };
        if name.is_empty() {
            return Err(OqlParseError {
                offset,
                message: "empty property key".into(),
            });
        }
        self.advance()?;
        Ok(name)
    }

    fn parse_rel_kind(&mut self) -> Result<String, OqlParseError> {
        let (offset, token) = self
            .current
            .clone()
            .ok_or_else(|| self.error("expected relationship kind"))?;
        let name = match token {
            Token::Ident(name) => name,
            Token::StringLit(name) => name,
            _ => {
                return Err(OqlParseError {
                    offset,
                    message: "expected relationship kind".into(),
                });
            }
        };
        let normalized = normalize_relationship_kind(&name);
        if normalized.is_empty() {
            return Err(OqlParseError {
                offset,
                message: "empty relationship kind".into(),
            });
        }
        self.advance()?;
        Ok(normalized)
    }

    fn parse_usize(&mut self) -> Result<usize, OqlParseError> {
        let (offset, token) = self
            .current
            .clone()
            .ok_or_else(|| self.error("expected integer"))?;
        let Token::Number(value) = token else {
            return Err(OqlParseError {
                offset,
                message: "expected integer".into(),
            });
        };
        let parsed = usize::try_from(value).map_err(|_| OqlParseError {
            offset,
            message: "integer is too large".into(),
        })?;
        self.advance()?;
        Ok(parsed)
    }

    fn parse_u32(&mut self) -> Result<u32, OqlParseError> {
        let (offset, token) = self
            .current
            .clone()
            .ok_or_else(|| self.error("expected integer"))?;
        let Token::Number(value) = token else {
            return Err(OqlParseError {
                offset,
                message: "expected integer".into(),
            });
        };
        let parsed = u32::try_from(value).map_err(|_| OqlParseError {
            offset,
            message: "integer is too large".into(),
        })?;
        self.advance()?;
        Ok(parsed)
    }

    fn is_keyword(&self, keyword: &str) -> bool {
        matches!(
            self.peek(),
            Some((_, Token::Ident(name))) if name.eq_ignore_ascii_case(keyword)
        )
    }
}

fn parse_provenance_token(raw: &str) -> Option<Provenance> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "col" | "collected" | "collector" | "auto" => Some(Provenance::Collected),
        "ext" | "external" | "original" => Some(Provenance::External),
        "anl" | "analyst" | "human" | "user" => Some(Provenance::Analyst),
        "ai" | "agent" => Some(Provenance::Agent),
        _ => None,
    }
}

/// Parses an OQL source string into a typed query AST.
pub fn parse_oql(source: &str) -> Result<OqlQuery, OqlParseError> {
    Parser::new(source)?.parse_query()
}

/// Evaluates a parsed query over already-visible investigation data.
///
/// Callers must compose `snapshot_as_of` / `redact_investigation` before this.
///
/// Every `within N hops of …` predicate is resolved once up front (before the
/// entity loop) so missing/ambiguous anchors always error — even under
/// `AND`/`OR` short-circuiting or an empty investigation — and each hop clause
/// runs a single BFS rather than one per entity.
pub fn evaluate_oql(
    data: &InvestigationData,
    query: &OqlQuery,
    context: OqlEvalContext,
) -> Result<Vec<OqlMatch>, OqlEvalError> {
    let graph = VisibleGraphIndex::build(data);
    let reachable = precompute_within_hops(data, &graph, &query.expression)?;
    let mut matched = Vec::new();
    for entity in data
        .entities
        .iter()
        .filter(|entity| !data.is_absorbed(entity.id))
    {
        if eval_expr(data, &graph, &reachable, entity, &query.expression, context) {
            matched.push(entity_match(entity, graph.degree(entity.id)));
        }
    }
    sort_matches(&mut matched, query.order_by);
    if let Some(limit) = query.limit {
        matched.truncate(limit);
    }
    Ok(matched)
}

/// Parses then evaluates OQL in one step.
pub fn run_oql(
    data: &InvestigationData,
    source: &str,
    context: OqlEvalContext,
) -> Result<Vec<OqlMatch>, String> {
    let query = parse_oql(source).map_err(|error| error.to_string())?;
    evaluate_oql(data, &query, context).map_err(|error| error.to_string())
}

/// Picks the stricter (lower sensitivity) of two optional marking ceilings.
pub fn stricter_marking(left: Option<Marking>, right: Option<Marking>) -> Option<Marking> {
    match (left, right) {
        (None, None) => None,
        (Some(value), None) | (None, Some(value)) => Some(value),
        (Some(left), Some(right)) => {
            if left.sensitivity_rank() <= right.sensitivity_rank() {
                Some(left)
            } else {
                Some(right)
            }
        }
    }
}

struct VisibleGraphIndex {
    degrees: HashMap<Uuid, usize>,
    adjacency: HashMap<Uuid, BTreeSet<Uuid>>,
    rel_kinds: HashMap<Uuid, HashSet<String>>,
}

impl VisibleGraphIndex {
    fn build(data: &InvestigationData) -> Self {
        let visible: HashSet<Uuid> = data
            .entities
            .iter()
            .filter(|entity| !data.is_absorbed(entity.id))
            .map(|entity| entity.id)
            .collect();
        let mut adjacency: HashMap<Uuid, BTreeSet<Uuid>> = HashMap::new();
        let mut rel_kinds: HashMap<Uuid, HashSet<String>> = HashMap::new();
        for relationship in &data.relationships {
            let from_id = data.canonical_id(relationship.from_id);
            let to_id = data.canonical_id(relationship.to_id);
            if from_id == to_id {
                continue;
            }
            if !visible.contains(&from_id) || !visible.contains(&to_id) {
                continue;
            }
            adjacency.entry(from_id).or_default().insert(to_id);
            adjacency.entry(to_id).or_default().insert(from_id);
            let kind = normalize_relationship_kind(&relationship.kind);
            rel_kinds.entry(from_id).or_default().insert(kind.clone());
            rel_kinds.entry(to_id).or_default().insert(kind);
        }
        let mut degrees = HashMap::new();
        for entity_id in &visible {
            degrees.insert(
                *entity_id,
                adjacency.get(entity_id).map_or(0, BTreeSet::len),
            );
        }
        Self {
            degrees,
            adjacency,
            rel_kinds,
        }
    }

    fn degree(&self, entity_id: Uuid) -> usize {
        self.degrees.get(&entity_id).copied().unwrap_or(0)
    }

    fn has_rel(&self, entity_id: Uuid, kind: &str) -> bool {
        self.rel_kinds
            .get(&entity_id)
            .is_some_and(|kinds| kinds.contains(kind))
    }

    /// Entities reachable from `start` within at most `hops` undirected steps
    /// (including `start` itself at distance 0).
    fn reachable_within(&self, start: Uuid, hops: u32) -> HashSet<Uuid> {
        let mut seen = HashSet::new();
        let mut queue = VecDeque::new();
        seen.insert(start);
        queue.push_back((start, 0u32));
        while let Some((node, distance)) = queue.pop_front() {
            if distance >= hops {
                continue;
            }
            let Some(neighbors) = self.adjacency.get(&node) else {
                continue;
            };
            for neighbor in neighbors {
                if !seen.insert(*neighbor) {
                    continue;
                }
                queue.push_back((*neighbor, distance + 1));
            }
        }
        seen
    }
}

fn precompute_within_hops(
    data: &InvestigationData,
    graph: &VisibleGraphIndex,
    expr: &OqlExpr,
) -> Result<HashMap<(u32, String), HashSet<Uuid>>, OqlEvalError> {
    let mut reachable = HashMap::new();
    collect_within_hops(data, graph, expr, &mut reachable)?;
    Ok(reachable)
}

fn collect_within_hops(
    data: &InvestigationData,
    graph: &VisibleGraphIndex,
    expr: &OqlExpr,
    reachable: &mut HashMap<(u32, String), HashSet<Uuid>>,
) -> Result<(), OqlEvalError> {
    match expr {
        OqlExpr::Predicate(OqlPredicate::WithinHops { hops, anchor }) => {
            let key = (*hops, anchor.clone());
            if reachable.contains_key(&key) {
                return Ok(());
            }
            let anchor_id = resolve_anchor(data, anchor)?;
            reachable.insert(key, graph.reachable_within(anchor_id, *hops));
            Ok(())
        }
        OqlExpr::Predicate(_) => Ok(()),
        OqlExpr::Not(inner) => collect_within_hops(data, graph, inner, reachable),
        OqlExpr::And(left, right) | OqlExpr::Or(left, right) => {
            collect_within_hops(data, graph, left, reachable)?;
            collect_within_hops(data, graph, right, reachable)
        }
    }
}

fn entity_match(entity: &Entity, degree: usize) -> OqlMatch {
    OqlMatch {
        entity_id: entity.id,
        kind: entity.kind.as_str().to_string(),
        value: entity.value.clone(),
        label: entity.label.clone(),
        degree,
        created_at: entity.created_at,
    }
}

fn sort_matches(matches: &mut [OqlMatch], order_by: Option<(OqlOrderKey, OqlOrderDir)>) {
    matches.sort_by(|left, right| {
        let primary = match order_by {
            None => std::cmp::Ordering::Equal,
            Some((OqlOrderKey::Label, dir)) => {
                apply_dir(cmp_ignore_case(&left.label, &right.label), dir)
            }
            Some((OqlOrderKey::Kind, dir)) => apply_dir(left.kind.cmp(&right.kind), dir),
            Some((OqlOrderKey::Degree, dir)) => apply_dir(left.degree.cmp(&right.degree), dir),
            Some((OqlOrderKey::CreatedAt, dir)) => {
                apply_dir(left.created_at.cmp(&right.created_at), dir)
            }
        };
        primary.then_with(|| left.entity_id.cmp(&right.entity_id))
    });
}

fn apply_dir(ordering: std::cmp::Ordering, dir: OqlOrderDir) -> std::cmp::Ordering {
    match dir {
        OqlOrderDir::Asc => ordering,
        OqlOrderDir::Desc => ordering.reverse(),
    }
}

fn cmp_ignore_case(left: &str, right: &str) -> std::cmp::Ordering {
    left.to_ascii_lowercase()
        .cmp(&right.to_ascii_lowercase())
        .then_with(|| left.cmp(right))
}

fn eval_expr(
    data: &InvestigationData,
    graph: &VisibleGraphIndex,
    reachable: &HashMap<(u32, String), HashSet<Uuid>>,
    entity: &Entity,
    expr: &OqlExpr,
    context: OqlEvalContext,
) -> bool {
    match expr {
        OqlExpr::Predicate(predicate) => {
            eval_predicate(data, graph, reachable, entity, predicate, context)
        }
        OqlExpr::Not(inner) => !eval_expr(data, graph, reachable, entity, inner, context),
        OqlExpr::And(left, right) => {
            eval_expr(data, graph, reachable, entity, left, context)
                && eval_expr(data, graph, reachable, entity, right, context)
        }
        OqlExpr::Or(left, right) => {
            eval_expr(data, graph, reachable, entity, left, context)
                || eval_expr(data, graph, reachable, entity, right, context)
        }
    }
}

fn eval_predicate(
    data: &InvestigationData,
    graph: &VisibleGraphIndex,
    reachable: &HashMap<(u32, String), HashSet<Uuid>>,
    entity: &Entity,
    predicate: &OqlPredicate,
    context: OqlEvalContext,
) -> bool {
    match predicate {
        OqlPredicate::KindEq(kind) => entity.kind == *kind,
        OqlPredicate::KindIn(kinds) => kinds.contains(&entity.kind),
        OqlPredicate::LabelEq(wanted) => entity.label.eq_ignore_ascii_case(wanted),
        OqlPredicate::LabelContains(wanted) => contains_ignore_case(&entity.label, wanted),
        OqlPredicate::ProvenanceEq(wanted) => entity.provenance == *wanted,
        OqlPredicate::ProvenanceIn(values) => values.contains(&entity.provenance),
        OqlPredicate::MarkingEq(wanted) => entity.marking() == *wanted,
        OqlPredicate::MarkingLe(wanted) => {
            entity.marking().sensitivity_rank() <= wanted.sensitivity_rank()
        }
        OqlPredicate::Tag(wanted) => entity_has_tag(entity, wanted),
        OqlPredicate::PropEq(key, wanted) => prop_values(data, entity, key, context)
            .iter()
            .any(|value| value == wanted),
        OqlPredicate::PropContains(key, wanted) => prop_values(data, entity, key, context)
            .iter()
            .any(|value| contains_ignore_case(value, wanted)),
        OqlPredicate::HasProp(key) => !prop_values(data, entity, key, context).is_empty(),
        OqlPredicate::AdmiraltyGe(target) => entity_meets_admiralty(data, entity, *target, context),
        OqlPredicate::DegreeEq(value) => graph.degree(entity.id) == *value,
        OqlPredicate::DegreeGe(value) => graph.degree(entity.id) >= *value,
        OqlPredicate::DegreeLe(value) => graph.degree(entity.id) <= *value,
        OqlPredicate::HasRel(kind) => graph.has_rel(entity.id, kind),
        OqlPredicate::WithinHops { hops, anchor } => reachable
            .get(&(*hops, anchor.clone()))
            .is_some_and(|set| set.contains(&entity.id)),
    }
}

fn contains_ignore_case(haystack: &str, needle: &str) -> bool {
    haystack
        .to_ascii_lowercase()
        .contains(&needle.to_ascii_lowercase())
}

fn entity_has_tag(entity: &Entity, wanted: &str) -> bool {
    entity
        .fields
        .iter()
        .any(|(key, value)| key.eq_ignore_ascii_case("tag") && value.eq_ignore_ascii_case(wanted))
}

fn assertion_is_active(assertion: &PropertyAssertion, known_at: Option<Timestamp>) -> bool {
    match known_at {
        Some(known_at) => !matches!(
            assertion.superseded_at,
            Some(superseded_at) if superseded_at <= known_at
        ),
        None => assertion.is_active(),
    }
}

fn prop_values(
    data: &InvestigationData,
    entity: &Entity,
    key: &str,
    context: OqlEvalContext,
) -> Vec<String> {
    let mut values: BTreeSet<String> = BTreeSet::new();
    let mut found_assertion = false;
    for assertion in &data.property_assertions {
        if assertion.entity_id != entity.id || assertion.key != key {
            continue;
        }
        found_assertion = true;
        if assertion_is_active(assertion, context.known_at) {
            values.insert(assertion.value.clone());
        }
    }
    if found_assertion {
        return values.into_iter().collect();
    }
    for (field_key, field_value) in entity.fields.iter() {
        if field_key == key {
            values.insert(field_value.to_string());
        }
    }
    values.into_iter().collect()
}

fn entity_meets_admiralty(
    data: &InvestigationData,
    entity: &Entity,
    target: AdmiraltyRating,
    context: OqlEvalContext,
) -> bool {
    let target_strength = target.strength();
    let meets = |grade: AdmiraltyRating| -> bool {
        let strength = grade.strength();
        strength.0 >= target_strength.0 && strength.1 >= target_strength.1
    };
    for source_id in &entity.source_ids {
        if let Some(source) = data.sources.iter().find(|source| source.id == *source_id)
            && let Some(grade) = source.admiralty
            && meets(grade)
        {
            return true;
        }
    }
    let entity_sources: HashSet<Uuid> = entity.source_ids.iter().copied().collect();
    for finding in &data.findings {
        let shares_source = finding
            .source_ids
            .iter()
            .any(|source_id| entity_sources.contains(source_id));
        if !shares_source {
            continue;
        }
        if let Some(grade) = finding.admiralty
            && meets(grade)
        {
            return true;
        }
    }
    for assertion in &data.property_assertions {
        if assertion.entity_id != entity.id || !assertion_is_active(assertion, context.known_at) {
            continue;
        }
        if let Some(grade) = assertion.admiralty
            && meets(grade)
        {
            return true;
        }
    }
    false
}

fn resolve_anchor(data: &InvestigationData, anchor: &str) -> Result<Uuid, OqlEvalError> {
    let trimmed = anchor.trim();
    if let Ok(id) = Uuid::parse_str(trimmed) {
        let canonical = data.canonical_id(id);
        if data
            .entities
            .iter()
            .any(|entity| entity.id == canonical && !data.is_absorbed(canonical))
        {
            return Ok(canonical);
        }
        return Err(OqlEvalError {
            message: format!("anchor entity {trimmed} is missing or absorbed"),
        });
    }
    let mut matches: Vec<Uuid> = data
        .entities
        .iter()
        .filter(|entity| !data.is_absorbed(entity.id) && entity.label.eq_ignore_ascii_case(trimmed))
        .map(|entity| entity.id)
        .collect();
    matches.sort();
    matches.dedup();
    match matches.as_slice() {
        [only] => Ok(*only),
        [] => Err(OqlEvalError {
            message: format!("no visible entity with label {trimmed:?}"),
        }),
        _ => Err(OqlEvalError {
            message: format!("ambiguous entity label {trimmed:?}"),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};

    use crate::model::{
        Confidence, Fields, Finding, InfoCredibility, Investigation, OBJECT_MARKING_FIELD,
        Provenance, Relationship, Source, SourceKind, SourceReliability, now,
    };

    fn stamp(year: i32, month: u32, day: u32) -> Timestamp {
        Utc.with_ymd_and_hms(year, month, day, 0, 0, 0)
            .single()
            .expect("timestamp")
    }

    fn empty_data() -> InvestigationData {
        let stamp = now();
        InvestigationData::empty(Investigation {
            id: Uuid::nil(),
            name: "oql".into(),
            description: String::new(),
            tags: Vec::new(),
            marking: Marking::Unmarked,
            created_at: stamp,
            updated_at: stamp,
        })
    }

    fn entity(
        id: Uuid,
        kind: EntityKind,
        value: &str,
        label: &str,
        provenance: Provenance,
        created_at: Timestamp,
    ) -> Entity {
        Entity {
            id,
            investigation_id: Uuid::nil(),
            seq: 1,
            kind,
            value: value.into(),
            label: label.into(),
            notes: String::new(),
            provenance,
            fields: Fields::new(),
            source_ids: Vec::new(),
            created_at,
            updated_at: created_at,
        }
    }

    fn edge(id: Uuid, from: Uuid, to: Uuid, kind: &str) -> Relationship {
        Relationship {
            id,
            investigation_id: Uuid::nil(),
            seq: 1,
            from_id: from,
            to_id: to,
            kind: kind.into(),
            provenance: Provenance::Collected,
            confidence: Confidence::Medium,
            notes: String::new(),
            source_ids: Vec::new(),
            created_at: stamp(2024, 1, 1),
            valid_from: None,
            valid_to: None,
        }
    }

    #[test]
    fn parses_precedence_not_and_or() {
        let query = parse_oql(r#"NOT kind = domain AND label = "a" OR kind = ip"#).expect("parse");
        match query.expression {
            OqlExpr::Or(left, right) => {
                assert!(matches!(*left, OqlExpr::And(_, _)));
                assert!(matches!(
                    *right,
                    OqlExpr::Predicate(OqlPredicate::KindEq(EntityKind::Ip))
                ));
            }
            other => panic!("expected OR root, got {other:?}"),
        }
    }

    #[test]
    fn rejects_unknown_kind_provenance_marking_admiralty_and_depth() {
        assert!(parse_oql("kind = domian").is_err());
        assert!(parse_oql("provenance = ZZ").is_err());
        assert!(parse_oql("marking = tlp:purple").is_err());
        assert!(parse_oql("admiralty >= Z9").is_err());
        assert!(parse_oql("within 0 hops of \"a\"").is_err());
        assert!(parse_oql("within 7 hops of \"a\"").is_err());
        let mut nested = String::from("kind = domain");
        for _ in 0..MAX_DEPTH + 2 {
            nested = format!("NOT ({nested})");
        }
        let error = parse_oql(&nested).expect_err("depth");
        assert!(error.message.contains("MAX_DEPTH"));
    }

    #[test]
    fn evaluates_every_predicate_family() {
        let a = Uuid::from_u128(1);
        let b = Uuid::from_u128(2);
        let c = Uuid::from_u128(3);
        let source_id = Uuid::from_u128(10);
        let mut data = empty_data();
        let mut alice = entity(
            a,
            EntityKind::Person,
            "alice",
            "Alice",
            Provenance::Analyst,
            stamp(2024, 1, 2),
        );
        alice.fields.push("tag", "vip");
        alice.fields.push("role", "admin");
        alice
            .fields
            .set(OBJECT_MARKING_FIELD, Marking::TlpGreen.as_str());
        alice.source_ids.push(source_id);
        let bob = entity(
            b,
            EntityKind::Domain,
            "example.com",
            "Example",
            Provenance::Collected,
            stamp(2024, 1, 3),
        );
        let carol = entity(
            c,
            EntityKind::Ip,
            "1.2.3.4",
            "Edge",
            Provenance::Agent,
            stamp(2024, 1, 4),
        );
        data.entities.extend([alice, bob, carol]);
        data.relationships
            .push(edge(Uuid::from_u128(20), a, b, "mentions"));
        data.relationships
            .push(edge(Uuid::from_u128(21), b, c, "resolves_to"));
        data.sources.push(Source {
            id: source_id,
            investigation_id: Uuid::nil(),
            seq: 1,
            kind: SourceKind::Manual,
            title: "note".into(),
            url: None,
            retrieved_at: stamp(2024, 1, 1),
            last_seen_at: None,
            published_at: None,
            author: None,
            collector: None,
            content_hash: None,
            snapshot_path: None,
            content: String::new(),
            fields: Fields::new(),
            notes: String::new(),
            provenance: Provenance::External,
            page_id: None,
            job_id: None,
            admiralty: Some(AdmiraltyRating::new(
                SourceReliability::A,
                InfoCredibility::One,
            )),
        });
        let finding_source = Uuid::from_u128(11);
        data.sources.push(Source {
            id: finding_source,
            investigation_id: Uuid::nil(),
            seq: 2,
            kind: SourceKind::Manual,
            title: "finding source".into(),
            url: None,
            retrieved_at: stamp(2024, 1, 1),
            last_seen_at: None,
            published_at: None,
            author: None,
            collector: None,
            content_hash: None,
            snapshot_path: None,
            content: String::new(),
            fields: Fields::new(),
            notes: String::new(),
            provenance: Provenance::Collected,
            page_id: None,
            job_id: None,
            admiralty: None,
        });
        data.entities
            .iter_mut()
            .find(|entity| entity.id == b)
            .expect("domain")
            .source_ids
            .push(finding_source);
        data.findings.push(Finding {
            id: Uuid::from_u128(30),
            investigation_id: Uuid::nil(),
            seq: 1,
            page_id: None,
            title: "f".into(),
            details: String::new(),
            confidence: Confidence::Medium,
            provenance: Provenance::Analyst,
            source_ids: vec![finding_source],
            marking: Marking::Unmarked,
            admiralty: Some(AdmiraltyRating::new(
                SourceReliability::B,
                InfoCredibility::Two,
            )),
            created_at: stamp(2024, 1, 1),
            updated_at: stamp(2024, 1, 1),
        });
        data.property_assertions.push(PropertyAssertion {
            id: Uuid::from_u128(40),
            investigation_id: Uuid::nil(),
            entity_id: b,
            key: "registrar".into(),
            value: "NameCheap".into(),
            provenance: Provenance::Collected,
            confidence: Confidence::High,
            source_id: None,
            asserted_by: String::new(),
            asserted_at: stamp(2024, 1, 1),
            superseded_at: None,
            superseded_by: None,
            valid_from: None,
            valid_to: None,
            admiralty: None,
        });

        let ids = |query: &str| -> Vec<Uuid> {
            run_oql(&data, query, OqlEvalContext::default())
                .expect("run")
                .into_iter()
                .map(|item| item.entity_id)
                .collect()
        };

        assert_eq!(ids(r#"kind = person"#), vec![a]);
        assert_eq!(ids(r#"kind IN (domain, ip)"#), vec![b, c]);
        assert_eq!(ids(r#"label = "alice""#), vec![a]);
        assert_eq!(ids(r#"label ~ "ex""#), vec![b]);
        assert_eq!(ids(r#"provenance = ANL"#), vec![a]);
        assert_eq!(ids(r#"provenance IN (COL, AI)"#), vec![b, c]);
        assert_eq!(ids(r#"marking = tlp:green"#), vec![a]);
        assert_eq!(ids(r#"marking <= tlp:clear"#), vec![b, c]);
        assert_eq!(ids(r#"marking <= unmarked"#), vec![b, c]);
        assert_eq!(ids(r#"tag = "VIP""#), vec![a]);
        assert_eq!(ids(r#"prop.role = "admin""#), vec![a]);
        assert_eq!(ids(r#"prop.registrar ~ "cheap""#), vec![b]);
        assert_eq!(ids(r#"has prop.role"#), vec![a]);
        assert_eq!(ids(r#"admiralty >= B2"#), vec![a, b]);
        assert_eq!(ids(r#"degree = 2"#), vec![b]);
        assert_eq!(ids(r#"degree >= 1"#), vec![a, b, c]);
        assert_eq!(ids(r#"has rel resolves_to"#), vec![b, c]);
        assert_eq!(ids(r#"within 1 hops of "Alice""#), vec![a, b]);
        assert_eq!(ids(r#"within 2 hops of "Alice""#), vec![a, b, c]);
    }

    #[test]
    fn order_by_and_limit_are_deterministic() {
        let a = Uuid::from_u128(1);
        let b = Uuid::from_u128(2);
        let c = Uuid::from_u128(3);
        let mut data = empty_data();
        data.entities.push(entity(
            a,
            EntityKind::Person,
            "a",
            "B",
            Provenance::Collected,
            stamp(2024, 1, 1),
        ));
        data.entities.push(entity(
            b,
            EntityKind::Person,
            "b",
            "A",
            Provenance::Collected,
            stamp(2024, 1, 2),
        ));
        data.entities.push(entity(
            c,
            EntityKind::Person,
            "c",
            "A",
            Provenance::Collected,
            stamp(2024, 1, 3),
        ));
        let matches = run_oql(
            &data,
            r#"kind = person ORDER BY label ASC LIMIT 2"#,
            OqlEvalContext::default(),
        )
        .expect("run");
        assert_eq!(
            matches
                .iter()
                .map(|item| item.entity_id)
                .collect::<Vec<_>>(),
            vec![b, c]
        );
    }

    #[test]
    fn redacted_neighbors_do_not_count_for_degree_or_hops() {
        let visible = Uuid::from_u128(1);
        let secret = Uuid::from_u128(2);
        let mut data = empty_data();
        data.entities.push(entity(
            visible,
            EntityKind::Person,
            "v",
            "Visible",
            Provenance::Collected,
            stamp(2024, 1, 1),
        ));
        let mut hidden = entity(
            secret,
            EntityKind::Person,
            "s",
            "Secret",
            Provenance::Collected,
            stamp(2024, 1, 1),
        );
        hidden
            .fields
            .set(OBJECT_MARKING_FIELD, Marking::TlpRed.as_str());
        data.entities.push(hidden);
        data.relationships
            .push(edge(Uuid::from_u128(9), visible, secret, "mentions"));
        let (redacted, _) = crate::model::redact_investigation(&data, Marking::TlpGreen);
        let matches = run_oql(
            &redacted,
            r#"label = "Visible" AND degree = 0"#,
            OqlEvalContext::default(),
        )
        .expect("run");
        assert_eq!(matches.len(), 1);
        let hops = run_oql(
            &redacted,
            r#"within 1 hops of "Visible""#,
            OqlEvalContext::default(),
        )
        .expect("hops");
        assert_eq!(hops.len(), 1);
        assert_eq!(hops[0].entity_id, visible);
    }

    #[test]
    fn prop_respects_known_at_instead_of_is_active_alone() {
        let entity_id = Uuid::from_u128(1);
        let mut data = empty_data();
        data.entities.push(entity(
            entity_id,
            EntityKind::Domain,
            "example.com",
            "Example",
            Provenance::Collected,
            stamp(2024, 1, 1),
        ));
        data.property_assertions.push(PropertyAssertion {
            id: Uuid::from_u128(2),
            investigation_id: Uuid::nil(),
            entity_id,
            key: "owner".into(),
            value: "old".into(),
            provenance: Provenance::Collected,
            confidence: Confidence::Medium,
            source_id: None,
            asserted_by: String::new(),
            asserted_at: stamp(2024, 1, 1),
            superseded_at: Some(stamp(2024, 6, 1)),
            superseded_by: Some(Uuid::from_u128(3)),
            valid_from: None,
            valid_to: None,
            admiralty: None,
        });
        data.property_assertions.push(PropertyAssertion {
            id: Uuid::from_u128(3),
            investigation_id: Uuid::nil(),
            entity_id,
            key: "owner".into(),
            value: "new".into(),
            provenance: Provenance::Collected,
            confidence: Confidence::Medium,
            source_id: None,
            asserted_by: String::new(),
            asserted_at: stamp(2024, 6, 1),
            superseded_at: None,
            superseded_by: None,
            valid_from: None,
            valid_to: None,
            admiralty: None,
        });
        let mid = OqlEvalContext {
            known_at: Some(stamp(2024, 3, 1)),
        };
        let matches = run_oql(&data, r#"prop.owner = "old""#, mid).expect("run");
        assert_eq!(matches.len(), 1);
        let current =
            run_oql(&data, r#"prop.owner = "old""#, OqlEvalContext::default()).expect("current");
        assert!(current.is_empty());
    }

    #[test]
    fn stricter_marking_picks_lower_ceiling() {
        assert_eq!(
            stricter_marking(Some(Marking::TlpAmber), Some(Marking::TlpGreen)),
            Some(Marking::TlpGreen)
        );
        assert_eq!(
            stricter_marking(None, Some(Marking::TlpRed)),
            Some(Marking::TlpRed)
        );
    }

    #[test]
    fn within_hops_errors_on_missing_or_ambiguous_label() {
        let mut data = empty_data();
        data.entities.push(entity(
            Uuid::from_u128(1),
            EntityKind::Person,
            "a",
            "Twin",
            Provenance::Collected,
            stamp(2024, 1, 1),
        ));
        data.entities.push(entity(
            Uuid::from_u128(2),
            EntityKind::Person,
            "b",
            "Twin",
            Provenance::Collected,
            stamp(2024, 1, 1),
        ));
        let error = run_oql(
            &data,
            r#"within 1 hops of "Twin""#,
            OqlEvalContext::default(),
        )
        .expect_err("ambiguous");
        assert!(error.contains("ambiguous"));
        let missing = run_oql(
            &data,
            r#"within 1 hops of "Nobody""#,
            OqlEvalContext::default(),
        )
        .expect_err("missing");
        assert!(missing.contains("no visible entity"));
    }

    #[test]
    fn within_hops_anchor_errors_even_when_and_short_circuits() {
        // No ip entities: without pre-resolution, `kind = ip AND within …` would
        // short-circuit to [] and hide the missing-anchor error.
        let mut data = empty_data();
        data.entities.push(entity(
            Uuid::from_u128(1),
            EntityKind::Domain,
            "example.com",
            "Example",
            Provenance::Collected,
            stamp(2024, 1, 1),
        ));
        let error = run_oql(
            &data,
            r#"kind = ip AND within 1 hops of "Nobody""#,
            OqlEvalContext::default(),
        )
        .expect_err("missing anchor must error");
        assert!(
            error.contains("no visible entity"),
            "expected missing-anchor error, got {error}"
        );
        let empty = empty_data();
        let empty_error = run_oql(
            &empty,
            r#"within 1 hops of "Nobody""#,
            OqlEvalContext::default(),
        )
        .expect_err("empty investigation must still resolve anchors");
        assert!(empty_error.contains("no visible entity"));
    }
}
