//! Case-wide FTS5 search over `search_index`.

use color_eyre::eyre::{Result, eyre};
use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use uuid::Uuid;

use crate::model::{SearchCursor, SearchItemKind, build_match_query};
use crate::sanitize::sanitize_line;

use super::Store;
use super::rows::{RowExt, id};

pub const DEFAULT_SEARCH_LIMIT: u32 = 50;
pub const MAX_SEARCH_LIMIT: u32 = 200;
pub const DEFAULT_GLOBAL_SEARCH_LIMIT: u32 = 25;
pub const MAX_GLOBAL_SEARCH_LIMIT: u32 = 100;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SearchHit {
    pub kind: SearchItemKind,
    pub item_id: Uuid,
    pub seq: i64,
    pub short_ref: String,
    pub title: String,
    pub snippet: String,
    pub rank: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SearchPage {
    pub query: String,
    pub match_query: String,
    pub hits: Vec<SearchHit>,
    pub next_cursor: Option<String>,
}

/// Raw FTS5 hit across the workspace (before TLP isolation / enrichment).
#[derive(Clone, Debug, PartialEq)]
pub struct RawGlobalSearchHit {
    pub investigation_id: Uuid,
    pub kind: SearchItemKind,
    pub item_id: Uuid,
    pub seq: i64,
    pub title: String,
    pub snippet: String,
    pub rank: f64,
}

#[derive(Clone, Debug, Default)]
pub struct SearchOptions<'a> {
    pub kind: Option<SearchItemKind>,
    pub limit: Option<u32>,
    pub cursor: Option<&'a str>,
}

impl Store {
    /// Full-text search within one investigation. Empty/whitespace queries return no hits.
    pub fn search_case(
        &self,
        investigation_id: Uuid,
        query: &str,
        options: SearchOptions<'_>,
    ) -> Result<SearchPage> {
        let limit = options
            .limit
            .unwrap_or(DEFAULT_SEARCH_LIMIT)
            .clamp(1, MAX_SEARCH_LIMIT);
        let Some(match_query) = build_match_query(query) else {
            return Ok(SearchPage {
                query: query.to_string(),
                match_query: String::new(),
                hits: Vec::new(),
                next_cursor: None,
            });
        };
        let cursor = match options.cursor {
            Some(raw) if !raw.trim().is_empty() => {
                Some(SearchCursor::decode(raw).map_err(|error| eyre!(error))?)
            }
            _ => None,
        };
        let kind_filter = options.kind.map(|kind| kind.as_str().to_string());
        let fetch_limit = i64::from(limit) + 1;
        let sql = r#"
            SELECT
                kind,
                item_id,
                seq,
                title,
                snippet(search_index, 5, '', '', '…', 16) AS snippet,
                bm25(search_index) AS rank
            FROM search_index
            WHERE search_index MATCH ?1
              AND investigation_id = ?2
              AND (?3 IS NULL OR kind = ?3)
              AND (
                    ?4 IS NULL
                    OR bm25(search_index) > ?4
                    OR (bm25(search_index) = ?4 AND kind > ?5)
                    OR (bm25(search_index) = ?4 AND kind = ?5 AND item_id > ?6)
              )
            ORDER BY bm25(search_index) ASC, kind ASC, item_id ASC
            LIMIT ?7
        "#;
        let cursor_rank = cursor.as_ref().map(|value| value.rank);
        let cursor_kind = cursor.as_ref().map(|value| value.kind.as_str().to_string());
        let cursor_item = cursor.as_ref().map(|value| id(&value.item_id));
        let mut statement = self.connection().prepare(sql)?;
        let mut rows = statement.query(params![
            match_query,
            id(&investigation_id),
            kind_filter,
            cursor_rank,
            cursor_kind,
            cursor_item,
            fetch_limit,
        ])?;
        let mut hits = Vec::new();
        while let Some(row) = rows.next()? {
            let kind_raw: String = row.get(0)?;
            let kind = kind_raw
                .parse::<SearchItemKind>()
                .map_err(|error| eyre!(error))?;
            let item_id = row.uuid(1)?;
            let seq: i64 = row.get(2)?;
            let title: String = row.get(3)?;
            let snippet: String = row.get(4)?;
            let rank: f64 = row.get(5)?;
            hits.push(SearchHit {
                kind,
                item_id,
                seq,
                short_ref: format!("{}-{seq}", kind.short_prefix()),
                title: sanitize_line(&title).into_owned(),
                snippet: sanitize_line(&snippet).into_owned(),
                rank,
            });
        }
        let next_cursor = if hits.len() > limit as usize {
            hits.pop();
            hits.last().map(|hit| {
                SearchCursor {
                    rank: hit.rank,
                    kind: hit.kind,
                    item_id: hit.item_id,
                }
                .encode()
            })
        } else {
            None
        };
        Ok(SearchPage {
            query: query.to_string(),
            match_query,
            hits,
            next_cursor,
        })
    }

    /// Full-text search across every investigation in the workspace.
    ///
    /// Empty/whitespace queries return no hits. Does not apply marking ceilings —
    /// callers in `query::search_all_cases_view` enforce TLP isolation.
    pub fn search_all_cases(
        &self,
        query: &str,
        kind: Option<SearchItemKind>,
    ) -> Result<Vec<RawGlobalSearchHit>> {
        let Some(match_query) = build_match_query(query) else {
            return Ok(Vec::new());
        };
        let kind_filter = kind.map(|value| value.as_str().to_string());
        let sql = r#"
            SELECT
                investigation_id,
                kind,
                item_id,
                seq,
                title,
                snippet(search_index, 5, '', '', '…', 16) AS snippet,
                bm25(search_index) AS rank
            FROM search_index
            WHERE search_index MATCH ?1
              AND (?2 IS NULL OR kind = ?2)
            ORDER BY bm25(search_index) ASC, kind ASC, item_id ASC
        "#;
        let mut statement = self.connection().prepare(sql)?;
        let mut rows = statement.query(params![match_query, kind_filter])?;
        let mut hits = Vec::new();
        while let Some(row) = rows.next()? {
            let investigation_id = row.uuid(0)?;
            let kind_raw: String = row.get(1)?;
            let kind = kind_raw
                .parse::<SearchItemKind>()
                .map_err(|error| eyre!(error))?;
            let item_id = row.uuid(2)?;
            let seq: i64 = row.get(3)?;
            let title: String = row.get(4)?;
            let snippet: String = row.get(5)?;
            let rank: f64 = row.get(6)?;
            hits.push(RawGlobalSearchHit {
                investigation_id,
                kind,
                item_id,
                seq,
                title: sanitize_line(&title).into_owned(),
                snippet: sanitize_line(&snippet).into_owned(),
                rank,
            });
        }
        Ok(hits)
    }

    /// Whether the open SQLite build includes FTS5.
    pub fn fts5_available(&self) -> Result<bool> {
        fts5_is_available(self.connection())
    }

    /// Counts rows in `search_index` (doctor / integrity helpers).
    pub fn search_index_count(&self) -> Result<i64> {
        let count: i64 =
            self.connection()
                .query_row("SELECT COUNT(*) FROM search_index", [], |row| row.get(0))?;
        Ok(count)
    }

    /// Verifies every `search_index` row still points at a live source row.
    pub fn search_index_orphans(&self) -> Result<Vec<String>> {
        let mut orphans = Vec::new();
        let sql = r#"
            SELECT kind, item_id FROM search_index
            WHERE (kind = 'entity' AND NOT EXISTS (SELECT 1 FROM entities e WHERE e.id = search_index.item_id))
               OR (kind = 'source' AND NOT EXISTS (SELECT 1 FROM sources s WHERE s.id = search_index.item_id))
               OR (kind = 'finding' AND NOT EXISTS (SELECT 1 FROM findings f WHERE f.id = search_index.item_id))
               OR (kind = 'note' AND NOT EXISTS (SELECT 1 FROM notes n WHERE n.id = search_index.item_id))
               OR (kind = 'event' AND NOT EXISTS (SELECT 1 FROM events ev WHERE ev.id = search_index.item_id))
               OR (kind = 'hypothesis' AND NOT EXISTS (SELECT 1 FROM hypotheses h WHERE h.id = search_index.item_id))
            LIMIT 20
        "#;
        let mut statement = self.connection().prepare(sql)?;
        let mut rows = statement.query([])?;
        while let Some(row) = rows.next()? {
            let kind: String = row.get(0)?;
            let item_id: String = row.get(1)?;
            orphans.push(format!("{kind}:{item_id}"));
        }
        Ok(orphans)
    }
}

/// Confirms the bundled SQLite build exposes FTS5 (compile-time feature + runtime).
pub fn fts5_is_available(connection: &rusqlite::Connection) -> Result<bool> {
    let enabled: i64 = connection.query_row(
        "SELECT sqlite_compileoption_used('ENABLE_FTS5')",
        [],
        |row| row.get(0),
    )?;
    if enabled != 1 {
        return Ok(false);
    }
    let probe = connection
        .query_row(
            "SELECT name FROM pragma_module_list WHERE name = 'fts5'",
            [],
            |row| row.get::<_, String>(0),
        )
        .optional()?;
    Ok(probe.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        Confidence, EntityKind, NewEvent, NewSource, PageKind, Provenance, SourceKind,
        TimelineKind, now,
    };
    use crate::storage::evidence::NewFinding;
    use crate::storage::{NewPage, NewSourceRecord};

    fn seeded_store() -> (Store, Uuid) {
        let mut store = Store::open_in_memory().expect("store");
        assert!(fts5_is_available(store.connection()).expect("fts5"));
        let investigation = store
            .create_investigation("Search Case", "")
            .expect("investigation");
        let page = store
            .create_page(NewPage::new(
                investigation.id,
                "Domain",
                PageKind::Domain,
                Some("example.com"),
            ))
            .expect("page");
        let entity_id = page.entity_id.expect("domain entity");
        store
            .update_entity(entity_id, "Example Corp domain", "notes about example.com")
            .expect("update entity");
        let mut source = NewSource::collected(SourceKind::Document, "rdap", "WHOIS example.com");
        source.url = Some("https://example.com".into());
        source.content = "Registrar alice@example.com contacted 203.0.113.10".into();
        let source = store
            .add_source(NewSourceRecord {
                investigation_id: investigation.id,
                page_id: Some(page.id),
                job_id: None,
                source,
            })
            .expect("source");
        store
            .update_source_notes(source.id, "foo-bar:baz")
            .expect("source notes");
        store
            .create_finding(NewFinding {
                investigation_id: investigation.id,
                page_id: Some(page.id),
                title: "Mail gap on example.com".into(),
                details: "No SPF for alice@example.com".into(),
                confidence: Confidence::Medium,
                provenance: Provenance::Analyst,
                source_ids: Vec::new(),
            })
            .expect("finding");
        store
            .create_note(
                investigation.id,
                Some(page.id),
                "Analyst note\nMentions 203.0.113.10 and foo-bar:baz",
                Provenance::Analyst,
            )
            .expect("note");
        store
            .add_event(
                investigation.id,
                NewEvent::instant(
                    now(),
                    TimelineKind::Observed,
                    "Sighting of example.com",
                    None,
                    None,
                ),
                Provenance::Analyst,
                Vec::new(),
            )
            .expect("event");
        let _ = EntityKind::Domain;
        (store, investigation.id)
    }

    #[test]
    fn fts5_queries_never_error_on_tricky_input() {
        let (store, investigation_id) = seeded_store();
        for query in [
            "example.com",
            "alice@example.com",
            "203.0.113.10",
            "foo-bar:baz",
            "\"unclosed",
            "NOT",
            "",
            "   ",
            "OR NEAR(",
        ] {
            store
                .search_case(investigation_id, query, SearchOptions::default())
                .unwrap_or_else(|error| panic!("query {query:?} failed: {error}"));
        }
        let domain = store
            .search_case(investigation_id, "example.com", SearchOptions::default())
            .expect("domain search");
        assert!(
            !domain.hits.is_empty(),
            "expected hits for example.com, match={}",
            domain.match_query
        );
    }

    #[test]
    fn kind_filter_and_cursor_pagination_are_stable() {
        let (store, investigation_id) = seeded_store();
        let first = store
            .search_case(
                investigation_id,
                "example.com",
                SearchOptions {
                    kind: None,
                    limit: Some(2),
                    cursor: None,
                },
            )
            .expect("page 1");
        assert_eq!(first.hits.len(), 2);
        let cursor = first.next_cursor.as_deref().expect("cursor");
        let second = store
            .search_case(
                investigation_id,
                "example.com",
                SearchOptions {
                    kind: None,
                    limit: Some(2),
                    cursor: Some(cursor),
                },
            )
            .expect("page 2");
        assert!(!second.hits.is_empty());
        let first_ids: Vec<Uuid> = first.hits.iter().map(|hit| hit.item_id).collect();
        for hit in &second.hits {
            assert!(
                !first_ids.contains(&hit.item_id),
                "duplicate across pages: {}",
                hit.item_id
            );
        }
        let entities = store
            .search_case(
                investigation_id,
                "example.com",
                SearchOptions {
                    kind: Some(SearchItemKind::Entity),
                    limit: Some(10),
                    cursor: None,
                },
            )
            .expect("entities");
        assert!(!entities.hits.is_empty());
        assert!(
            entities
                .hits
                .iter()
                .all(|hit| hit.kind == SearchItemKind::Entity)
        );
    }

    #[test]
    fn triggers_sync_insert_update_delete_and_investigation_cleanup() {
        let (store, investigation_id) = seeded_store();
        let before = store.search_index_count().expect("count");
        assert!(before >= 5);
        let note = store
            .create_note(
                investigation_id,
                None,
                "unique-token-xyzzy",
                Provenance::Analyst,
            )
            .expect("note");
        let found = store
            .search_case(
                investigation_id,
                "unique-token-xyzzy",
                SearchOptions::default(),
            )
            .expect("search");
        assert_eq!(found.hits.len(), 1);
        assert_eq!(found.hits[0].item_id, note.id);
        store
            .update_note(note.id, "renamed-token-plugh")
            .expect("update note");
        let updated = store
            .search_case(
                investigation_id,
                "renamed-token-plugh",
                SearchOptions::default(),
            )
            .expect("updated search");
        assert_eq!(updated.hits.len(), 1);
        let stale = store
            .search_case(
                investigation_id,
                "unique-token-xyzzy",
                SearchOptions::default(),
            )
            .expect("stale");
        assert!(stale.hits.is_empty());
        store.delete_note(note.id).expect("delete note");
        let after_delete = store
            .search_case(
                investigation_id,
                "renamed-token-plugh",
                SearchOptions::default(),
            )
            .expect("deleted");
        assert!(after_delete.hits.is_empty());
        store
            .delete_investigation(investigation_id)
            .expect("delete case");
        let orphans = store.search_index_orphans().expect("orphans");
        assert!(orphans.is_empty(), "orphans after case delete: {orphans:?}");
        let remaining: i64 = store
            .connection()
            .query_row(
                "SELECT COUNT(*) FROM search_index WHERE investigation_id = ?1",
                params![id(&investigation_id)],
                |row| row.get(0),
            )
            .expect("remaining");
        assert_eq!(remaining, 0);
    }
}
