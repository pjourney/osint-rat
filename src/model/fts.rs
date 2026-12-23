//! Full-text search query sanitizer and cursor helpers.
//!
//! User text must never reach SQLite `MATCH` raw. Every token is quoted so FTS5
//! operators, punctuation, and unbalanced quotes cannot produce a syntax error.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Indexed row kinds in `search_index`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchItemKind {
    Entity,
    Event,
    Finding,
    Hypothesis,
    Note,
    Source,
}

impl SearchItemKind {
    pub const ALL: [SearchItemKind; 6] = [
        SearchItemKind::Entity,
        SearchItemKind::Event,
        SearchItemKind::Finding,
        SearchItemKind::Hypothesis,
        SearchItemKind::Note,
        SearchItemKind::Source,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            SearchItemKind::Entity => "entity",
            SearchItemKind::Event => "event",
            SearchItemKind::Finding => "finding",
            SearchItemKind::Hypothesis => "hypothesis",
            SearchItemKind::Note => "note",
            SearchItemKind::Source => "source",
        }
    }

    pub fn short_prefix(self) -> &'static str {
        match self {
            SearchItemKind::Entity => "E",
            SearchItemKind::Event => "C",
            SearchItemKind::Finding => "F",
            SearchItemKind::Hypothesis => "H",
            SearchItemKind::Note => "N",
            SearchItemKind::Source => "S",
        }
    }
}

impl fmt::Display for SearchItemKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for SearchItemKind {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "entity" => Ok(SearchItemKind::Entity),
            "event" => Ok(SearchItemKind::Event),
            "finding" => Ok(SearchItemKind::Finding),
            "hypothesis" => Ok(SearchItemKind::Hypothesis),
            "note" => Ok(SearchItemKind::Note),
            "source" => Ok(SearchItemKind::Source),
            other => Err(format!(
                "unknown search kind {other:?}; use entity, source, finding, note, event, or hypothesis"
            )),
        }
    }
}

/// Builds a safe FTS5 `MATCH` expression from arbitrary user input.
///
/// Returns `None` for empty or whitespace-only input (callers should return no rows
/// without executing `MATCH`). Multi-term queries become `AND`-joined quoted tokens
/// with a trailing `*` on each token for prefix matching. Domains, emails, IPs, and
/// similar OSINT identifiers stay one token when they use `.` `@` `-` `:` `_`.
pub fn build_match_query(raw: &str) -> Option<String> {
    let tokens = tokenize_user_query(raw);
    if tokens.is_empty() {
        return None;
    }
    let parts: Vec<String> = tokens
        .into_iter()
        .map(|token| format!("{}*", quote_fts_token(&token)))
        .collect();
    Some(parts.join(" AND "))
}

/// Splits user input into searchable tokens without interpreting FTS operators.
pub fn tokenize_user_query(raw: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    for character in raw.chars() {
        if is_token_char(character) {
            current.push(character);
            continue;
        }
        if !current.is_empty() {
            tokens.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn is_token_char(character: char) -> bool {
    character.is_alphanumeric() || matches!(character, '.' | '@' | '-' | '_' | ':')
}

fn quote_fts_token(token: &str) -> String {
    let escaped = token.replace('"', "\"\"");
    format!("\"{escaped}\"")
}

/// Opaque pagination cursor: BM25 rank, kind, item id.
#[derive(Clone, Debug, PartialEq)]
pub struct SearchCursor {
    pub rank: f64,
    pub kind: SearchItemKind,
    pub item_id: Uuid,
}

impl SearchCursor {
    pub fn encode(&self) -> String {
        // Preserve the exact BM25 bit pattern so keyset pagination never
        // re-includes the boundary row after a decimal round-trip.
        format!(
            "v1:{bits}:{kind}:{item_id}",
            bits = self.rank.to_bits(),
            kind = self.kind,
            item_id = self.item_id
        )
    }

    pub fn decode(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        let rest = trimmed
            .strip_prefix("v1:")
            .ok_or_else(|| "invalid search cursor".to_string())?;
        let mut parts = rest.splitn(3, ':');
        let rank_raw = parts
            .next()
            .ok_or_else(|| "invalid search cursor".to_string())?;
        let kind_raw = parts
            .next()
            .ok_or_else(|| "invalid search cursor".to_string())?;
        let item_raw = parts
            .next()
            .ok_or_else(|| "invalid search cursor".to_string())?;
        let bits: u64 = rank_raw
            .parse()
            .map_err(|_| "invalid search cursor rank".to_string())?;
        let rank = f64::from_bits(bits);
        let kind = SearchItemKind::from_str(kind_raw)?;
        let item_id =
            Uuid::parse_str(item_raw).map_err(|_| "invalid search cursor item id".to_string())?;
        Ok(Self {
            rank,
            kind,
            item_id,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_and_whitespace_queries_are_none() {
        assert_eq!(build_match_query(""), None);
        assert_eq!(build_match_query("   \t\n"), None);
        assert_eq!(build_match_query("\"\" (( ))"), None);
    }

    #[test]
    fn osint_identifiers_stay_single_quoted_tokens() {
        let domain = build_match_query("example.com").expect("domain");
        assert_eq!(domain, "\"example.com\"*");
        let email = build_match_query("alice@example.com").expect("email");
        assert_eq!(email, "\"alice@example.com\"*");
        let ip = build_match_query("203.0.113.10").expect("ip");
        assert_eq!(ip, "\"203.0.113.10\"*");
        let hyphen = build_match_query("foo-bar:baz").expect("hyphen");
        assert_eq!(hyphen, "\"foo-bar:baz\"*");
    }

    #[test]
    fn tricky_punctuation_never_emits_raw_operators() {
        let unclosed = build_match_query("\"unclosed").expect("unclosed");
        assert_eq!(unclosed, "\"unclosed\"*");
        // Operator words are literal quoted tokens, never FTS operators.
        assert_eq!(build_match_query("NOT").expect("not"), "\"NOT\"*");
        let mixed = build_match_query("example.com OR NOT \"oops").expect("mixed");
        assert_eq!(
            mixed,
            "\"example.com\"* AND \"OR\"* AND \"NOT\"* AND \"oops\"*"
        );
        assert!(!mixed.contains(" OR "));
        assert!(!mixed.contains(" NOT "));
    }

    #[test]
    fn multi_term_queries_are_and_joined() {
        let actual = build_match_query("api example.com").expect("multi");
        assert_eq!(actual, "\"api\"* AND \"example.com\"*");
    }

    #[test]
    fn cursor_round_trips() {
        let input = SearchCursor {
            rank: -1.25,
            kind: SearchItemKind::Finding,
            item_id: Uuid::parse_str("aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee").expect("uuid"),
        };
        let encoded = input.encode();
        let actual = SearchCursor::decode(&encoded).expect("decode");
        assert_eq!(actual.kind, input.kind);
        assert_eq!(actual.item_id, input.item_id);
        assert!((actual.rank - input.rank).abs() < f64::EPSILON);
    }

    #[test]
    fn search_kind_parse_rejects_unknown() {
        assert!(SearchItemKind::from_str("page").is_err());
        assert_eq!(
            SearchItemKind::from_str("ENTITY").expect("entity"),
            SearchItemKind::Entity
        );
    }
}
