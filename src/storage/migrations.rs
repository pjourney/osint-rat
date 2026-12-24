//! Versioned schema migrations. Migrations are append-only: never edit a released migration,
//! add a new one instead.

use rusqlite::{Connection, params};

use crate::model::now;

/// `(version, description, SQL)`.
pub const MIGRATIONS: &[(i64, &str, &str)] = &[
    (1, "initial schema", V1),
    (
        2,
        "ontology runtime: proposal audit actor and link-type catalog",
        V2,
    ),
    (
        3,
        "entity resolution bags with reversible property and source writes",
        V3,
    ),
    (
        4,
        "playbook runs and watch-set automations (local; not archived)",
        V4,
    ),
    (
        5,
        "first-class event objects with entity links (intervals and instants)",
        V5,
    ),
    (
        6,
        "investigation markings, append-only audit log, and case members",
        V6,
    ),
    (
        7,
        "resolution rejections (persisted not-same entity pairs)",
        V7,
    ),
    (
        8,
        "FTS5 search_index across entities, sources, findings, notes, events",
        V8,
    ),
    (
        9,
        "property_assertions with per-property provenance and supersede history",
        V9,
    ),
    (
        10,
        "SHA-256 hash-chained audit log with append-only delete guard",
        V10,
    ),
    (11, "competing hypotheses and ACH evidence matrix", V11),
    (
        12,
        "bi-temporal validity windows on relationships and property_assertions",
        V12,
    ),
    (
        13,
        "NATO Admiralty grades on sources, findings, and property_assertions",
        V13,
    ),
    (14, "saved OQL views per investigation", V14),
    (
        15,
        "per-investigation ontology schemas for conformance validation",
        V15,
    ),
    (
        16,
        "declarative passive watch rules and deterministic alerts",
        V16,
    ),
    (
        17,
        "immutable entity merge ledger for transactional safe unmerge",
        V17,
    ),
];

const V1: &str = r#"
CREATE TABLE investigations (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    tags TEXT NOT NULL DEFAULT '[]',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE UNIQUE INDEX investigations_name ON investigations (name COLLATE NOCASE);

CREATE TABLE entities (
    id TEXT PRIMARY KEY,
    investigation_id TEXT NOT NULL REFERENCES investigations (id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    kind TEXT NOT NULL,
    value TEXT NOT NULL,
    label TEXT NOT NULL DEFAULT '',
    notes TEXT NOT NULL DEFAULT '',
    provenance TEXT NOT NULL,
    fields TEXT NOT NULL DEFAULT '[]',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE (investigation_id, seq),
    UNIQUE (investigation_id, kind, value)
);

CREATE TABLE pages (
    id TEXT PRIMARY KEY,
    investigation_id TEXT NOT NULL REFERENCES investigations (id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    title TEXT NOT NULL,
    kind TEXT NOT NULL,
    target TEXT,
    description TEXT NOT NULL DEFAULT '',
    notes TEXT NOT NULL DEFAULT '',
    entity_id TEXT REFERENCES entities (id) ON DELETE SET NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE (investigation_id, seq)
);

CREATE TABLE sources (
    id TEXT PRIMARY KEY,
    investigation_id TEXT NOT NULL REFERENCES investigations (id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    kind TEXT NOT NULL,
    title TEXT NOT NULL,
    url TEXT,
    retrieved_at TEXT NOT NULL,
    last_seen_at TEXT,
    published_at TEXT,
    author TEXT,
    collector TEXT,
    content_hash TEXT,
    snapshot_path TEXT,
    content TEXT NOT NULL DEFAULT '',
    fields TEXT NOT NULL DEFAULT '[]',
    notes TEXT NOT NULL DEFAULT '',
    provenance TEXT NOT NULL,
    page_id TEXT REFERENCES pages (id) ON DELETE SET NULL,
    job_id TEXT,
    UNIQUE (investigation_id, seq)
);
CREATE INDEX sources_dedupe ON sources (investigation_id, collector, content_hash);

CREATE TABLE findings (
    id TEXT PRIMARY KEY,
    investigation_id TEXT NOT NULL REFERENCES investigations (id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    page_id TEXT REFERENCES pages (id) ON DELETE SET NULL,
    title TEXT NOT NULL,
    details TEXT NOT NULL DEFAULT '',
    confidence TEXT NOT NULL,
    provenance TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE (investigation_id, seq)
);

CREATE TABLE finding_sources (
    finding_id TEXT NOT NULL REFERENCES findings (id) ON DELETE CASCADE,
    source_id TEXT NOT NULL REFERENCES sources (id) ON DELETE CASCADE,
    PRIMARY KEY (finding_id, source_id)
);

CREATE TABLE entity_sources (
    entity_id TEXT NOT NULL REFERENCES entities (id) ON DELETE CASCADE,
    source_id TEXT NOT NULL REFERENCES sources (id) ON DELETE CASCADE,
    PRIMARY KEY (entity_id, source_id)
);

CREATE TABLE page_entities (
    page_id TEXT NOT NULL REFERENCES pages (id) ON DELETE CASCADE,
    entity_id TEXT NOT NULL REFERENCES entities (id) ON DELETE CASCADE,
    PRIMARY KEY (page_id, entity_id)
);

CREATE TABLE relationships (
    id TEXT PRIMARY KEY,
    investigation_id TEXT NOT NULL REFERENCES investigations (id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    from_id TEXT NOT NULL REFERENCES entities (id) ON DELETE CASCADE,
    to_id TEXT NOT NULL REFERENCES entities (id) ON DELETE CASCADE,
    kind TEXT NOT NULL,
    provenance TEXT NOT NULL,
    confidence TEXT NOT NULL,
    notes TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL,
    UNIQUE (investigation_id, seq),
    UNIQUE (from_id, kind, to_id)
);

CREATE TABLE relationship_sources (
    relationship_id TEXT NOT NULL REFERENCES relationships (id) ON DELETE CASCADE,
    source_id TEXT NOT NULL REFERENCES sources (id) ON DELETE CASCADE,
    PRIMARY KEY (relationship_id, source_id)
);

CREATE TABLE notes (
    id TEXT PRIMARY KEY,
    investigation_id TEXT NOT NULL REFERENCES investigations (id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    page_id TEXT REFERENCES pages (id) ON DELETE SET NULL,
    body TEXT NOT NULL,
    provenance TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE (investigation_id, seq)
);

CREATE TABLE artifacts (
    id TEXT PRIMARY KEY,
    investigation_id TEXT NOT NULL REFERENCES investigations (id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    page_id TEXT REFERENCES pages (id) ON DELETE SET NULL,
    kind TEXT NOT NULL,
    name TEXT NOT NULL,
    path TEXT NOT NULL,
    mime TEXT,
    size_bytes INTEGER NOT NULL DEFAULT 0,
    sha256 TEXT,
    fields TEXT NOT NULL DEFAULT '[]',
    source_id TEXT REFERENCES sources (id) ON DELETE SET NULL,
    created_at TEXT NOT NULL,
    UNIQUE (investigation_id, seq),
    UNIQUE (investigation_id, path)
);

CREATE TABLE timeline_events (
    id TEXT PRIMARY KEY,
    investigation_id TEXT NOT NULL REFERENCES investigations (id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    occurred_at TEXT NOT NULL,
    kind TEXT NOT NULL,
    title TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    provenance TEXT NOT NULL,
    source_id TEXT REFERENCES sources (id) ON DELETE SET NULL,
    entity_id TEXT REFERENCES entities (id) ON DELETE SET NULL,
    page_id TEXT REFERENCES pages (id) ON DELETE SET NULL,
    created_at TEXT NOT NULL,
    UNIQUE (investigation_id, seq),
    UNIQUE (investigation_id, kind, occurred_at, title)
);

CREATE TABLE jobs (
    id TEXT PRIMARY KEY,
    investigation_id TEXT REFERENCES investigations (id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    kind TEXT NOT NULL,
    label TEXT NOT NULL,
    description TEXT NOT NULL,
    status TEXT NOT NULL,
    program TEXT,
    args TEXT NOT NULL DEFAULT '[]',
    created_at TEXT NOT NULL,
    started_at TEXT,
    finished_at TEXT,
    progress TEXT,
    log TEXT NOT NULL DEFAULT '',
    stderr TEXT NOT NULL DEFAULT '',
    result TEXT,
    error TEXT,
    page_id TEXT REFERENCES pages (id) ON DELETE SET NULL
);
CREATE INDEX jobs_investigation ON jobs (investigation_id, seq);

CREATE TABLE agent_runs (
    id TEXT PRIMARY KEY,
    investigation_id TEXT NOT NULL REFERENCES investigations (id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    thread_id TEXT NOT NULL,
    page_id TEXT REFERENCES pages (id) ON DELETE SET NULL,
    agent_name TEXT NOT NULL,
    program TEXT NOT NULL,
    args TEXT NOT NULL DEFAULT '[]',
    question TEXT NOT NULL,
    response TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL,
    error TEXT,
    focus TEXT,
    context_artifact_id TEXT REFERENCES artifacts (id) ON DELETE SET NULL,
    job_id TEXT,
    model TEXT,
    cost_usd REAL,
    created_at TEXT NOT NULL,
    finished_at TEXT,
    UNIQUE (investigation_id, seq)
);

CREATE TABLE proposals (
    id TEXT PRIMARY KEY,
    investigation_id TEXT NOT NULL REFERENCES investigations (id) ON DELETE CASCADE,
    agent_run_id TEXT NOT NULL REFERENCES agent_runs (id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    action TEXT NOT NULL,
    status TEXT NOT NULL,
    error TEXT,
    created_at TEXT NOT NULL,
    decided_at TEXT,
    UNIQUE (investigation_id, seq)
);

CREATE TABLE ui_state (
    scope TEXT NOT NULL,
    key TEXT NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (scope, key)
);
"#;

/// Action audit actor on proposals, plus first-seen link verbs per investigation.
/// Forward-only: do not edit. Property bags stay on `entities.fields`.
const V2: &str = r#"
ALTER TABLE proposals ADD COLUMN decided_by TEXT;

CREATE TABLE link_types (
    investigation_id TEXT NOT NULL REFERENCES investigations (id) ON DELETE CASCADE,
    kind TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    inverse TEXT,
    first_seen_at TEXT NOT NULL,
    PRIMARY KEY (investigation_id, kind)
);
"#;

/// Resolution bags. Forward-only: do not edit. Constituent entity rows stay in place.
const V3: &str = r#"
CREATE TABLE resolutions (
    id TEXT PRIMARY KEY,
    investigation_id TEXT NOT NULL REFERENCES investigations (id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    canonical_id TEXT NOT NULL REFERENCES entities (id) ON DELETE RESTRICT,
    constituent_ids TEXT NOT NULL,
    status TEXT NOT NULL,
    reason TEXT NOT NULL DEFAULT '',
    created_by TEXT NOT NULL,
    created_at TEXT NOT NULL,
    unresolved_by TEXT,
    unresolved_at TEXT,
    property_writes TEXT NOT NULL DEFAULT '[]',
    source_writes TEXT NOT NULL DEFAULT '[]',
    UNIQUE (investigation_id, seq)
);
CREATE INDEX resolutions_investigation ON resolutions (investigation_id, status);
"#;

/// Playbook runs and automations. Forward-only: do not edit. Not exported (like ui_state).
const V4: &str = r#"
CREATE TABLE playbook_runs (
    id TEXT PRIMARY KEY,
    investigation_id TEXT NOT NULL REFERENCES investigations (id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    playbook_id TEXT NOT NULL,
    playbook_name TEXT NOT NULL,
    seed_kind TEXT NOT NULL,
    seed_value TEXT NOT NULL,
    dry_run INTEGER NOT NULL DEFAULT 0,
    automation INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL,
    summary TEXT NOT NULL DEFAULT '',
    error TEXT,
    created_at TEXT NOT NULL,
    finished_at TEXT,
    UNIQUE (investigation_id, seq)
);
CREATE INDEX playbook_runs_investigation ON playbook_runs (investigation_id);

CREATE TABLE automations (
    id TEXT PRIMARY KEY,
    investigation_id TEXT NOT NULL REFERENCES investigations (id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    playbook_id TEXT NOT NULL,
    seed_kind TEXT NOT NULL,
    seed_value TEXT NOT NULL,
    interval_seconds INTEGER,
    enabled INTEGER NOT NULL DEFAULT 1,
    last_run_at TEXT,
    last_digest TEXT,
    created_at TEXT NOT NULL,
    UNIQUE (investigation_id, seq)
);
CREATE INDEX automations_investigation ON automations (investigation_id, playbook_id);
"#;

/// First-class Event objects. Forward-only: do not edit.
const V5: &str = r#"
CREATE TABLE events (
    id TEXT PRIMARY KEY,
    investigation_id TEXT NOT NULL REFERENCES investigations (id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    kind TEXT NOT NULL,
    title TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    started_at TEXT NOT NULL,
    ended_at TEXT,
    provenance TEXT NOT NULL,
    source_id TEXT REFERENCES sources (id) ON DELETE SET NULL,
    page_id TEXT REFERENCES pages (id) ON DELETE SET NULL,
    fields TEXT NOT NULL DEFAULT '[]',
    created_at TEXT NOT NULL,
    UNIQUE (investigation_id, seq),
    UNIQUE (investigation_id, kind, started_at, title)
);
CREATE INDEX events_investigation ON events (investigation_id, started_at);
CREATE TABLE event_entities (
    event_id TEXT NOT NULL REFERENCES events (id) ON DELETE CASCADE,
    entity_id TEXT NOT NULL REFERENCES entities (id) ON DELETE CASCADE,
    PRIMARY KEY (event_id, entity_id)
);
CREATE INDEX event_entities_entity ON event_entities (entity_id);
"#;

/// Markings, append-only audit, members. Forward-only: do not edit.
const V6: &str = r#"
ALTER TABLE investigations ADD COLUMN marking TEXT NOT NULL DEFAULT 'unmarked';

CREATE TABLE audit_log (
    id TEXT PRIMARY KEY,
    investigation_id TEXT NOT NULL REFERENCES investigations (id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    kind TEXT NOT NULL,
    actor TEXT NOT NULL,
    machine TEXT NOT NULL,
    occurred_at TEXT NOT NULL,
    summary TEXT NOT NULL,
    details TEXT NOT NULL DEFAULT '[]',
    target_ids TEXT NOT NULL DEFAULT '[]',
    UNIQUE (investigation_id, seq)
);
CREATE INDEX audit_log_investigation ON audit_log (investigation_id, seq);
CREATE TRIGGER audit_log_no_update BEFORE UPDATE ON audit_log
BEGIN
    SELECT RAISE(ABORT, 'audit_log is append-only');
END;

CREATE TABLE investigation_members (
    investigation_id TEXT NOT NULL REFERENCES investigations (id) ON DELETE CASCADE,
    user_id TEXT NOT NULL,
    role TEXT NOT NULL,
    added_by TEXT NOT NULL,
    added_at TEXT NOT NULL,
    PRIMARY KEY (investigation_id, user_id)
);
"#;

/// Persisted not-same decisions. Forward-only: do not edit. Local workbench table (not archived).
const V7: &str = r#"
CREATE TABLE resolution_rejections (
    investigation_id TEXT NOT NULL REFERENCES investigations (id) ON DELETE CASCADE,
    entity_a TEXT NOT NULL REFERENCES entities (id) ON DELETE CASCADE,
    entity_b TEXT NOT NULL REFERENCES entities (id) ON DELETE CASCADE,
    reason TEXT,
    created_at TEXT NOT NULL,
    CHECK (entity_a < entity_b),
    PRIMARY KEY (investigation_id, entity_a, entity_b)
);
CREATE INDEX resolution_rejections_investigation
    ON resolution_rejections (investigation_id);
"#;

/// Derived FTS5 index. Forward-only: do not edit. Not part of the archive format.
///
/// `unicode61` with OSINT `tokenchars` keeps hostnames, emails, IPs, and handles as single
/// tokens. Triggers keep the index in sync; investigation delete clears orphans even when
/// cascading deletes do not fire row DELETE triggers.
const V8: &str = r#"
CREATE VIRTUAL TABLE search_index USING fts5(
    investigation_id UNINDEXED,
    kind UNINDEXED,
    item_id UNINDEXED,
    seq UNINDEXED,
    title,
    body,
    tokenize = "unicode61 tokenchars '-_@.:'"
);

CREATE TRIGGER search_index_entities_ai AFTER INSERT ON entities BEGIN
    INSERT INTO search_index(investigation_id, kind, item_id, seq, title, body)
    VALUES (
        NEW.investigation_id,
        'entity',
        NEW.id,
        NEW.seq,
        CASE WHEN NEW.label != '' THEN NEW.label ELSE NEW.value END,
        trim(NEW.value || ' ' || NEW.label || ' ' || NEW.notes)
    );
END;
CREATE TRIGGER search_index_entities_au AFTER UPDATE ON entities BEGIN
    DELETE FROM search_index WHERE kind = 'entity' AND item_id = OLD.id;
    INSERT INTO search_index(investigation_id, kind, item_id, seq, title, body)
    VALUES (
        NEW.investigation_id,
        'entity',
        NEW.id,
        NEW.seq,
        CASE WHEN NEW.label != '' THEN NEW.label ELSE NEW.value END,
        trim(NEW.value || ' ' || NEW.label || ' ' || NEW.notes)
    );
END;
CREATE TRIGGER search_index_entities_ad AFTER DELETE ON entities BEGIN
    DELETE FROM search_index WHERE kind = 'entity' AND item_id = OLD.id;
END;

CREATE TRIGGER search_index_sources_ai AFTER INSERT ON sources BEGIN
    INSERT INTO search_index(investigation_id, kind, item_id, seq, title, body)
    VALUES (
        NEW.investigation_id,
        'source',
        NEW.id,
        NEW.seq,
        NEW.title,
        trim(coalesce(NEW.url, '') || ' ' || NEW.content || ' ' || NEW.notes)
    );
END;
CREATE TRIGGER search_index_sources_au AFTER UPDATE ON sources BEGIN
    DELETE FROM search_index WHERE kind = 'source' AND item_id = OLD.id;
    INSERT INTO search_index(investigation_id, kind, item_id, seq, title, body)
    VALUES (
        NEW.investigation_id,
        'source',
        NEW.id,
        NEW.seq,
        NEW.title,
        trim(coalesce(NEW.url, '') || ' ' || NEW.content || ' ' || NEW.notes)
    );
END;
CREATE TRIGGER search_index_sources_ad AFTER DELETE ON sources BEGIN
    DELETE FROM search_index WHERE kind = 'source' AND item_id = OLD.id;
END;

CREATE TRIGGER search_index_findings_ai AFTER INSERT ON findings BEGIN
    INSERT INTO search_index(investigation_id, kind, item_id, seq, title, body)
    VALUES (
        NEW.investigation_id,
        'finding',
        NEW.id,
        NEW.seq,
        NEW.title,
        NEW.details
    );
END;
CREATE TRIGGER search_index_findings_au AFTER UPDATE ON findings BEGIN
    DELETE FROM search_index WHERE kind = 'finding' AND item_id = OLD.id;
    INSERT INTO search_index(investigation_id, kind, item_id, seq, title, body)
    VALUES (
        NEW.investigation_id,
        'finding',
        NEW.id,
        NEW.seq,
        NEW.title,
        NEW.details
    );
END;
CREATE TRIGGER search_index_findings_ad AFTER DELETE ON findings BEGIN
    DELETE FROM search_index WHERE kind = 'finding' AND item_id = OLD.id;
END;

CREATE TRIGGER search_index_notes_ai AFTER INSERT ON notes BEGIN
    INSERT INTO search_index(investigation_id, kind, item_id, seq, title, body)
    VALUES (
        NEW.investigation_id,
        'note',
        NEW.id,
        NEW.seq,
        CASE
            WHEN length(trim(NEW.body)) = 0 THEN '(empty note)'
            WHEN instr(replace(NEW.body, char(13), ''), char(10)) = 0 THEN trim(NEW.body)
            ELSE trim(substr(
                replace(NEW.body, char(13), ''),
                1,
                instr(replace(NEW.body, char(13), ''), char(10)) - 1
            ))
        END,
        NEW.body
    );
END;
CREATE TRIGGER search_index_notes_au AFTER UPDATE ON notes BEGIN
    DELETE FROM search_index WHERE kind = 'note' AND item_id = OLD.id;
    INSERT INTO search_index(investigation_id, kind, item_id, seq, title, body)
    VALUES (
        NEW.investigation_id,
        'note',
        NEW.id,
        NEW.seq,
        CASE
            WHEN length(trim(NEW.body)) = 0 THEN '(empty note)'
            WHEN instr(replace(NEW.body, char(13), ''), char(10)) = 0 THEN trim(NEW.body)
            ELSE trim(substr(
                replace(NEW.body, char(13), ''),
                1,
                instr(replace(NEW.body, char(13), ''), char(10)) - 1
            ))
        END,
        NEW.body
    );
END;
CREATE TRIGGER search_index_notes_ad AFTER DELETE ON notes BEGIN
    DELETE FROM search_index WHERE kind = 'note' AND item_id = OLD.id;
END;

CREATE TRIGGER search_index_events_ai AFTER INSERT ON events BEGIN
    INSERT INTO search_index(investigation_id, kind, item_id, seq, title, body)
    VALUES (
        NEW.investigation_id,
        'event',
        NEW.id,
        NEW.seq,
        NEW.title,
        NEW.description
    );
END;
CREATE TRIGGER search_index_events_au AFTER UPDATE ON events BEGIN
    DELETE FROM search_index WHERE kind = 'event' AND item_id = OLD.id;
    INSERT INTO search_index(investigation_id, kind, item_id, seq, title, body)
    VALUES (
        NEW.investigation_id,
        'event',
        NEW.id,
        NEW.seq,
        NEW.title,
        NEW.description
    );
END;
CREATE TRIGGER search_index_events_ad AFTER DELETE ON events BEGIN
    DELETE FROM search_index WHERE kind = 'event' AND item_id = OLD.id;
END;

CREATE TRIGGER search_index_investigations_ad AFTER DELETE ON investigations BEGIN
    DELETE FROM search_index WHERE investigation_id = OLD.id;
END;

INSERT INTO search_index(investigation_id, kind, item_id, seq, title, body)
SELECT
    investigation_id,
    'entity',
    id,
    seq,
    CASE WHEN label != '' THEN label ELSE value END,
    trim(value || ' ' || label || ' ' || notes)
FROM entities;

INSERT INTO search_index(investigation_id, kind, item_id, seq, title, body)
SELECT
    investigation_id,
    'source',
    id,
    seq,
    title,
    trim(coalesce(url, '') || ' ' || content || ' ' || notes)
FROM sources;

INSERT INTO search_index(investigation_id, kind, item_id, seq, title, body)
SELECT investigation_id, 'finding', id, seq, title, details
FROM findings;

INSERT INTO search_index(investigation_id, kind, item_id, seq, title, body)
SELECT
    investigation_id,
    'note',
    id,
    seq,
    CASE
        WHEN length(trim(body)) = 0 THEN '(empty note)'
        WHEN instr(replace(body, char(13), ''), char(10)) = 0 THEN trim(body)
        ELSE trim(substr(
            replace(body, char(13), ''),
            1,
            instr(replace(body, char(13), ''), char(10)) - 1
        ))
    END,
    body
FROM notes;

INSERT INTO search_index(investigation_id, kind, item_id, seq, title, body)
SELECT investigation_id, 'event', id, seq, title, description
FROM events;
"#;

/// Per-property assertions. Forward-only: do not edit.
///
/// `entities.fields` stays the deterministic projection. V8→V9 backfills one active assertion
/// per field key (last value wins when the JSON bag holds duplicates), inheriting the entity's
/// provenance, first linked source, and timestamps.
const V9: &str = r#"
CREATE TABLE property_assertions (
    id TEXT PRIMARY KEY,
    investigation_id TEXT NOT NULL REFERENCES investigations (id) ON DELETE CASCADE,
    entity_id TEXT NOT NULL REFERENCES entities (id) ON DELETE CASCADE,
    key TEXT NOT NULL,
    value TEXT NOT NULL,
    provenance TEXT NOT NULL,
    confidence TEXT NOT NULL,
    source_id TEXT REFERENCES sources (id) ON DELETE SET NULL,
    asserted_by TEXT NOT NULL DEFAULT '',
    asserted_at TEXT NOT NULL,
    superseded_at TEXT,
    superseded_by TEXT REFERENCES property_assertions (id) ON DELETE SET NULL
);
CREATE INDEX property_assertions_entity_key
    ON property_assertions (entity_id, key, superseded_at);
CREATE INDEX property_assertions_investigation
    ON property_assertions (investigation_id, entity_id);

INSERT INTO property_assertions (
    id, investigation_id, entity_id, key, value, provenance, confidence,
    source_id, asserted_by, asserted_at, superseded_at, superseded_by
)
SELECT
    lower(hex(randomblob(4))) || '-' ||
        lower(hex(randomblob(2))) || '-' ||
        '4' || substr(lower(hex(randomblob(2))), 2) || '-' ||
        substr('89ab', abs(random()) % 4 + 1, 1) || substr(lower(hex(randomblob(2))), 2) || '-' ||
        lower(hex(randomblob(6))),
    e.investigation_id,
    e.id,
    json_extract(pair.value, '$[0]'),
    json_extract(pair.value, '$[1]'),
    e.provenance,
    'unknown',
    (
        SELECT es.source_id
        FROM entity_sources es
        WHERE es.entity_id = e.id
        ORDER BY es.source_id
        LIMIT 1
    ),
    '',
    e.updated_at,
    NULL,
    NULL
FROM entities e
JOIN json_each(e.fields) AS pair
WHERE json_valid(e.fields)
  AND json_type(e.fields) = 'array'
  AND json_type(pair.value) = 'array'
  AND json_array_length(pair.value) >= 2
  AND pair.rowid = (
      SELECT MAX(inner_pair.rowid)
      FROM json_each(e.fields) AS inner_pair
      WHERE json_type(inner_pair.value) = 'array'
        AND json_extract(inner_pair.value, '$[0]') = json_extract(pair.value, '$[0]')
  );
"#;

/// Hash-chained audit log. Forward-only: do not edit.
///
/// Adds `prev_hash` / `hash` and drops the V6 update trigger so the Rust backfill can write
/// hashes. Immutability triggers are installed after backfill in the same transaction.
const V10: &str = r#"
ALTER TABLE audit_log ADD COLUMN prev_hash TEXT NOT NULL DEFAULT '';
ALTER TABLE audit_log ADD COLUMN hash TEXT NOT NULL DEFAULT '';
DROP TRIGGER IF EXISTS audit_log_no_update;
DROP TRIGGER IF EXISTS audit_log_no_delete;
"#;

const V10_AUDIT_TRIGGERS: &str = r#"
CREATE TRIGGER audit_log_no_update BEFORE UPDATE ON audit_log
BEGIN
    SELECT RAISE(ABORT, 'audit log is append-only');
END;

CREATE TRIGGER audit_log_no_delete BEFORE DELETE ON audit_log
WHEN EXISTS (SELECT 1 FROM investigations WHERE id = OLD.investigation_id)
BEGIN
    SELECT RAISE(ABORT, 'audit log is append-only');
END;
"#;

/// Competing hypotheses + ACH evidence links + FTS triggers. Forward-only: do not edit.
const V11: &str = r#"
CREATE TABLE hypotheses (
    id TEXT PRIMARY KEY,
    investigation_id TEXT NOT NULL REFERENCES investigations (id) ON DELETE CASCADE,
    seq INTEGER NOT NULL,
    title TEXT NOT NULL,
    statement TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL,
    marking TEXT NOT NULL DEFAULT 'unmarked',
    provenance TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE (investigation_id, seq)
);

CREATE TABLE hypothesis_evidence (
    id TEXT PRIMARY KEY,
    investigation_id TEXT NOT NULL REFERENCES investigations (id) ON DELETE CASCADE,
    hypothesis_id TEXT NOT NULL REFERENCES hypotheses (id) ON DELETE CASCADE,
    evidence_kind TEXT NOT NULL,
    evidence_id TEXT NOT NULL,
    stance TEXT NOT NULL,
    weight TEXT NOT NULL DEFAULT 'medium',
    rationale TEXT NOT NULL DEFAULT '',
    provenance TEXT NOT NULL,
    created_at TEXT NOT NULL,
    UNIQUE (hypothesis_id, evidence_kind, evidence_id)
);
CREATE INDEX hypothesis_evidence_investigation
    ON hypothesis_evidence (investigation_id);
CREATE INDEX hypothesis_evidence_evidence
    ON hypothesis_evidence (evidence_kind, evidence_id);

CREATE TRIGGER search_index_hypotheses_ai AFTER INSERT ON hypotheses BEGIN
    INSERT INTO search_index(investigation_id, kind, item_id, seq, title, body)
    VALUES (
        NEW.investigation_id,
        'hypothesis',
        NEW.id,
        NEW.seq,
        NEW.title,
        trim(NEW.title || ' ' || NEW.statement)
    );
END;
CREATE TRIGGER search_index_hypotheses_au AFTER UPDATE ON hypotheses BEGIN
    DELETE FROM search_index WHERE kind = 'hypothesis' AND item_id = OLD.id;
    INSERT INTO search_index(investigation_id, kind, item_id, seq, title, body)
    VALUES (
        NEW.investigation_id,
        'hypothesis',
        NEW.id,
        NEW.seq,
        NEW.title,
        trim(NEW.title || ' ' || NEW.statement)
    );
END;
CREATE TRIGGER search_index_hypotheses_ad AFTER DELETE ON hypotheses BEGIN
    DELETE FROM search_index WHERE kind = 'hypothesis' AND item_id = OLD.id;
END;
"#;

/// Bi-temporal valid-time columns. Forward-only: do not edit.
///
/// Nullable `valid_from` / `valid_to` on relationships and property_assertions. Open ends are
/// unbounded. Existing rows stay fully open (both NULL).
const V12: &str = r#"
ALTER TABLE relationships ADD COLUMN valid_from TEXT;
ALTER TABLE relationships ADD COLUMN valid_to TEXT;
CREATE INDEX relationships_investigation_validity
    ON relationships (investigation_id, valid_from, valid_to);

ALTER TABLE property_assertions ADD COLUMN valid_from TEXT;
ALTER TABLE property_assertions ADD COLUMN valid_to TEXT;
CREATE INDEX property_assertions_investigation_validity
    ON property_assertions (investigation_id, valid_from, valid_to);
"#;

/// NATO Admiralty grades. Forward-only: do not edit.
///
/// Nullable `admiralty` text on sources, findings, and property_assertions. Stored as compact
/// `A1`‥`F6`. Existing rows stay ungraded (NULL).
const V13: &str = r#"
ALTER TABLE sources ADD COLUMN admiralty TEXT;
ALTER TABLE findings ADD COLUMN admiralty TEXT;
ALTER TABLE property_assertions ADD COLUMN admiralty TEXT;
"#;

/// Named OQL saved views. Forward-only: do not edit.
///
/// Views store query text (and optional default marking ceiling), not result snapshots.
const V14: &str = r#"
CREATE TABLE saved_views (
    id TEXT PRIMARY KEY,
    investigation_id TEXT NOT NULL REFERENCES investigations (id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    query TEXT NOT NULL,
    default_max_marking TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE (investigation_id, name COLLATE NOCASE)
);
CREATE INDEX saved_views_investigation ON saved_views (investigation_id, name COLLATE NOCASE);
"#;

/// Per-investigation ontology schemas. Forward-only: do not edit.
///
/// One JSON document per investigation. Absent row means no custom schema.
const V15: &str = r#"
CREATE TABLE ontology_schemas (
    investigation_id TEXT PRIMARY KEY REFERENCES investigations (id) ON DELETE CASCADE,
    schema_json TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
"#;

/// Declarative passive watch rules and deterministic alerts. Forward-only: do not edit.
///
/// Rules and alerts are archived as Format-5 additive `data.watch_rules` / `data.alerts`.
const V16: &str = r#"
CREATE TABLE watch_rules (
    id TEXT PRIMARY KEY,
    investigation_id TEXT NOT NULL REFERENCES investigations (id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    severity TEXT NOT NULL,
    condition_json TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1,
    max_marking TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX watch_rules_investigation ON watch_rules (investigation_id, name COLLATE NOCASE);
CREATE TABLE alerts (
    id TEXT PRIMARY KEY,
    investigation_id TEXT NOT NULL REFERENCES investigations (id) ON DELETE CASCADE,
    rule_id TEXT NOT NULL,
    rule_name TEXT NOT NULL,
    severity TEXT NOT NULL,
    status TEXT NOT NULL,
    provenance TEXT NOT NULL,
    fingerprint TEXT NOT NULL,
    title TEXT NOT NULL,
    summary TEXT NOT NULL,
    matched_entity_ids TEXT NOT NULL DEFAULT '[]',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    triaged_at TEXT,
    triage_note TEXT
);
CREATE INDEX alerts_investigation_status ON alerts (investigation_id, status);
CREATE INDEX alerts_rule_fingerprint ON alerts (rule_id, fingerprint);
"#;

/// Immutable pairwise merge ledger for transactional unmerge. Local workbench table (not archived).
/// Forward-only: do not edit.
const V17: &str = r#"
CREATE TABLE entity_merges (
    id TEXT PRIMARY KEY,
    investigation_id TEXT NOT NULL REFERENCES investigations (id) ON DELETE CASCADE,
    kept_entity_id TEXT NOT NULL,
    absorbed_entity_id TEXT NOT NULL,
    absorbed_entity_json TEXT NOT NULL,
    repointed_state_json TEXT NOT NULL,
    reason TEXT NOT NULL DEFAULT '',
    merged_by TEXT NOT NULL,
    merged_at TEXT NOT NULL,
    unmerged_at TEXT,
    unmerged_by TEXT,
    unmerge_reason TEXT
);
CREATE INDEX entity_merges_investigation_merged_at
    ON entity_merges (investigation_id, merged_at DESC);
CREATE INDEX entity_merges_kept ON entity_merges (investigation_id, kept_entity_id);
CREATE INDEX entity_merges_absorbed ON entity_merges (investigation_id, absorbed_entity_id);
"#;

/// Applies all pending migrations inside individual transactions. Returns the number applied.
pub fn migrate(connection: &mut Connection) -> rusqlite::Result<usize> {
    connection.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY,
            description TEXT NOT NULL,
            applied_at TEXT NOT NULL
        );",
    )?;
    let current = current_version(connection)?;
    let mut applied = 0;
    for (version, description, sql) in MIGRATIONS {
        if *version <= current {
            continue;
        }
        let transaction = connection.transaction()?;
        transaction.execute_batch(sql)?;
        if *version == 10 {
            backfill_audit_chain_hashes(&transaction)?;
            transaction.execute_batch(V10_AUDIT_TRIGGERS)?;
        }
        transaction.execute(
            "INSERT INTO schema_migrations (version, description, applied_at) VALUES (?1, ?2, ?3)",
            params![version, description, now().to_rfc3339()],
        )?;
        transaction.commit()?;
        applied += 1;
    }
    Ok(applied)
}

/// Deterministically seals every pre-V10 audit row per investigation, ordered by `seq`.
fn backfill_audit_chain_hashes(connection: &Connection) -> rusqlite::Result<()> {
    use super::rows::RowExt;
    use crate::model::{AUDIT_CHAIN_GENESIS, AuditEntry, AuditKind, hash_audit_entry};

    let mut statement = connection.prepare(
        "SELECT id, investigation_id, seq, kind, actor, machine, occurred_at, summary, details, target_ids
         FROM audit_log
         ORDER BY investigation_id, seq, rowid",
    )?;
    let rows = statement.query_map([], |row| {
        let kind_key: String = row.get(3)?;
        let kind = AuditKind::parse(&kind_key).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(
                3,
                rusqlite::types::Type::Text,
                Box::new(std::io::Error::other(error)),
            )
        })?;
        Ok(AuditEntry {
            id: row.uuid(0)?,
            investigation_id: row.uuid(1)?,
            seq: row.get(2)?,
            kind,
            actor: row.get(4)?,
            machine: row.get(5)?,
            occurred_at: row.timestamp(6)?,
            summary: row.get(7)?,
            details: row.json(8)?,
            target_ids: row.json(9)?,
            prev_hash: String::new(),
            hash: String::new(),
        })
    })?;
    let mut entries: Vec<AuditEntry> = rows.collect::<rusqlite::Result<_>>()?;
    let mut previous_investigation = None;
    let mut prev_hash = AUDIT_CHAIN_GENESIS.to_string();
    for entry in &mut entries {
        if previous_investigation != Some(entry.investigation_id) {
            previous_investigation = Some(entry.investigation_id);
            prev_hash = AUDIT_CHAIN_GENESIS.to_string();
        }
        entry.prev_hash = prev_hash.clone();
        entry.hash = hash_audit_entry(&entry.prev_hash, entry);
        connection.execute(
            "UPDATE audit_log SET prev_hash = ?1, hash = ?2 WHERE id = ?3",
            params![entry.prev_hash, entry.hash, entry.id.to_string()],
        )?;
        prev_hash = entry.hash.clone();
    }
    Ok(())
}

pub fn current_version(connection: &Connection) -> rusqlite::Result<i64> {
    connection.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
        [],
        |row| row.get(0),
    )
}

pub fn latest_version() -> i64 {
    MIGRATIONS
        .last()
        .map(|(version, _, _)| *version)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrations_apply_once_and_are_idempotent() {
        let mut connection = Connection::open_in_memory().expect("in-memory db");
        let first = migrate(&mut connection).expect("first migration");
        let second = migrate(&mut connection).expect("second migration");
        assert_eq!(first, MIGRATIONS.len());
        assert_eq!(second, 0);
        assert_eq!(
            current_version(&connection).expect("version"),
            latest_version()
        );
    }

    #[test]
    fn v2_is_forward_only_and_preserves_v1_rows() {
        let mut connection = Connection::open_in_memory().expect("in-memory db");
        connection
            .execute_batch(
                "CREATE TABLE schema_migrations (
                    version INTEGER PRIMARY KEY,
                    description TEXT NOT NULL,
                    applied_at TEXT NOT NULL
                );",
            )
            .expect("migrations table");
        connection.execute_batch(V1).expect("v1");
        connection
            .execute(
                "INSERT INTO schema_migrations (version, description, applied_at) VALUES (1, 'initial schema', ?1)",
                params![now().to_rfc3339()],
            )
            .expect("record v1");
        connection
            .execute(
                "INSERT INTO investigations (id, name, description, tags, created_at, updated_at)
                 VALUES ('11111111-1111-4111-8111-111111111111', 'V1 Case', '', '[]', ?1, ?1)",
                params![now().to_rfc3339()],
            )
            .expect("v1 investigation");
        connection
            .execute(
                "INSERT INTO agent_runs (id, investigation_id, seq, thread_id, page_id, agent_name, program, args, question, response, status, error, focus, context_artifact_id, job_id, model, cost_usd, created_at, finished_at)
                 VALUES ('22222222-2222-4222-8222-222222222222', '11111111-1111-4111-8111-111111111111', 1, '33333333-3333-4333-8333-333333333333', NULL, 'test', 'claude', '[]', 'q', '', 'succeeded', NULL, NULL, NULL, NULL, NULL, NULL, ?1, NULL)",
                params![now().to_rfc3339()],
            )
            .expect("v1 run");
        connection
            .execute(
                "INSERT INTO proposals (id, investigation_id, agent_run_id, seq, action, status, error, created_at, decided_at)
                 VALUES ('44444444-4444-4444-8444-444444444444', '11111111-1111-4111-8111-111111111111', '22222222-2222-4222-8222-222222222222', 1, '{\"action\":\"ADD_NOTE\",\"body\":\"hi\"}', 'accepted', NULL, ?1, ?1)",
                params![now().to_rfc3339()],
            )
            .expect("v1 proposal");
        connection
            .execute(
                "INSERT INTO entities (id, investigation_id, seq, kind, value, label, notes, provenance, fields, created_at, updated_at)
                 VALUES ('55555555-5555-4555-8555-555555555555', '11111111-1111-4111-8111-111111111111', 1, 'domain', 'example.com', '', '', 'analyst', '[]', ?1, ?1)",
                params![now().to_rfc3339()],
            )
            .expect("v1 entity");
        connection
            .execute(
                "INSERT INTO entities (id, investigation_id, seq, kind, value, label, notes, provenance, fields, created_at, updated_at)
                 VALUES ('66666666-6666-4666-8666-666666666666', '11111111-1111-4111-8111-111111111111', 2, 'ip', '192.0.2.10', '', '', 'collected', '[]', ?1, ?1)",
                params![now().to_rfc3339()],
            )
            .expect("v1 related entity");
        connection
            .execute(
                "INSERT INTO relationships (id, investigation_id, seq, from_id, to_id, kind, provenance, confidence, notes, created_at)
                 VALUES ('77777777-7777-4777-8777-777777777777', '11111111-1111-4111-8111-111111111111', 1, '55555555-5555-4555-8555-555555555555', '66666666-6666-4666-8666-666666666666', 'resolves_to', 'collected', 'medium', '', ?1)",
                params![now().to_rfc3339()],
            )
            .expect("v1 relationship");
        connection
            .execute(
                "INSERT INTO findings (id, investigation_id, seq, page_id, title, details, confidence, provenance, created_at, updated_at)
                 VALUES ('88888888-8888-4888-8888-888888888888', '11111111-1111-4111-8111-111111111111', 1, NULL, 'Apex domain is live', '', 'medium', 'analyst', ?1, ?1)",
                params![now().to_rfc3339()],
            )
            .expect("v1 finding");
        assert_eq!(current_version(&connection).expect("v1 version"), 1);
        let applied = migrate(&mut connection).expect("applies later versions");
        assert_eq!(applied, 16);
        assert_eq!(
            current_version(&connection).expect("latest"),
            latest_version()
        );
        assert_eq!(migrate(&mut connection).expect("idempotent"), 0);
        let decided_by: Option<String> = connection
            .query_row(
                "SELECT decided_by FROM proposals WHERE id = '44444444-4444-4444-8444-444444444444'",
                [],
                |row| row.get(0),
            )
            .expect("survives");
        assert!(decided_by.is_none());
        let entity_value: String = connection
            .query_row(
                "SELECT value FROM entities WHERE id = '55555555-5555-4555-8555-555555555555'",
                [],
                |row| row.get(0),
            )
            .expect("entity survives");
        assert_eq!(entity_value, "example.com");
        let relationship_kind: String = connection
            .query_row(
                "SELECT kind FROM relationships WHERE id = '77777777-7777-4777-8777-777777777777'",
                [],
                |row| row.get(0),
            )
            .expect("relationship survives");
        assert_eq!(relationship_kind, "resolves_to");
        let finding_title: String = connection
            .query_row(
                "SELECT title FROM findings WHERE id = '88888888-8888-4888-8888-888888888888'",
                [],
                |row| row.get(0),
            )
            .expect("finding survives");
        assert_eq!(finding_title, "Apex domain is live");
        let count: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'link_types'",
                [],
                |row| row.get(0),
            )
            .expect("link_types");
        assert_eq!(count, 1);
        let down: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM schema_migrations WHERE version > 17",
                [],
                |row| row.get(0),
            )
            .expect("no down migration");
        assert_eq!(down, 0);
        let events_table: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'events'",
                [],
                |row| row.get(0),
            )
            .expect("events");
        assert_eq!(events_table, 1);
        let resolutions: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'resolutions'",
                [],
                |row| row.get(0),
            )
            .expect("resolutions");
        assert_eq!(resolutions, 1);
    }

    #[test]
    fn v3_is_forward_only_and_preserves_v2_rows() {
        let mut connection = Connection::open_in_memory().expect("in-memory db");
        connection
            .execute_batch(
                "CREATE TABLE schema_migrations (
                    version INTEGER PRIMARY KEY,
                    description TEXT NOT NULL,
                    applied_at TEXT NOT NULL
                );",
            )
            .expect("migrations table");
        connection.execute_batch(V1).expect("v1");
        connection.execute_batch(V2).expect("v2");
        connection
            .execute(
                "INSERT INTO schema_migrations (version, description, applied_at) VALUES (1, 'initial schema', ?1), (2, 'ontology runtime', ?1)",
                params![now().to_rfc3339()],
            )
            .expect("record v1+v2");
        connection
            .execute(
                "INSERT INTO investigations (id, name, description, tags, created_at, updated_at)
                 VALUES ('11111111-1111-4111-8111-111111111111', 'V2 Case', '', '[]', ?1, ?1)",
                params![now().to_rfc3339()],
            )
            .expect("investigation");
        connection
            .execute(
                "INSERT INTO entities (id, investigation_id, seq, kind, value, label, notes, provenance, fields, created_at, updated_at)
                 VALUES ('55555555-5555-4555-8555-555555555555', '11111111-1111-4111-8111-111111111111', 1, 'domain', 'example.com', '', '', 'analyst', '[]', ?1, ?1)",
                params![now().to_rfc3339()],
            )
            .expect("entity");
        assert_eq!(current_version(&connection).expect("v2 version"), 2);
        let applied = migrate(&mut connection).expect("applies v3+");
        assert_eq!(applied, 15);
        assert_eq!(
            current_version(&connection).expect("latest"),
            latest_version()
        );
        assert_eq!(migrate(&mut connection).expect("idempotent"), 0);
        let entity_value: String = connection
            .query_row(
                "SELECT value FROM entities WHERE id = '55555555-5555-4555-8555-555555555555'",
                [],
                |row| row.get(0),
            )
            .expect("entity survives");
        assert_eq!(entity_value, "example.com");
        let count: i64 = connection
            .query_row("SELECT COUNT(*) FROM resolutions", [], |row| row.get(0))
            .expect("empty resolutions");
        assert_eq!(count, 0);
        let playbook_runs: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'playbook_runs'",
                [],
                |row| row.get(0),
            )
            .expect("playbook_runs");
        assert_eq!(playbook_runs, 1);
    }

    #[test]
    fn v4_is_forward_only_and_preserves_v3_rows() {
        let mut connection = Connection::open_in_memory().expect("in-memory db");
        connection
            .execute_batch(
                "CREATE TABLE schema_migrations (
                    version INTEGER PRIMARY KEY,
                    description TEXT NOT NULL,
                    applied_at TEXT NOT NULL
                );",
            )
            .expect("migrations table");
        connection.execute_batch(V1).expect("v1");
        connection.execute_batch(V2).expect("v2");
        connection.execute_batch(V3).expect("v3");
        connection
            .execute(
                "INSERT INTO schema_migrations (version, description, applied_at) VALUES (1, 'initial schema', ?1), (2, 'ontology runtime', ?1), (3, 'resolution bags', ?1)",
                params![now().to_rfc3339()],
            )
            .expect("record v1-v3");
        connection
            .execute(
                "INSERT INTO investigations (id, name, description, tags, created_at, updated_at)
                 VALUES ('11111111-1111-4111-8111-111111111111', 'V3 Case', '', '[]', ?1, ?1)",
                params![now().to_rfc3339()],
            )
            .expect("investigation");
        connection
            .execute(
                "INSERT INTO entities (id, investigation_id, seq, kind, value, label, notes, provenance, fields, created_at, updated_at)
                 VALUES ('55555555-5555-4555-8555-555555555555', '11111111-1111-4111-8111-111111111111', 1, 'domain', 'example.com', '', '', 'analyst', '[]', ?1, ?1)",
                params![now().to_rfc3339()],
            )
            .expect("entity");
        assert_eq!(current_version(&connection).expect("v3 version"), 3);
        let applied = migrate(&mut connection).expect("applies v4+");
        assert_eq!(applied, 14);
        assert_eq!(
            current_version(&connection).expect("latest"),
            latest_version()
        );
        assert_eq!(migrate(&mut connection).expect("idempotent"), 0);
        let entity_value: String = connection
            .query_row(
                "SELECT value FROM entities WHERE id = '55555555-5555-4555-8555-555555555555'",
                [],
                |row| row.get(0),
            )
            .expect("entity survives");
        assert_eq!(entity_value, "example.com");
        let down: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM schema_migrations WHERE version > 17",
                [],
                |row| row.get(0),
            )
            .expect("no down migration");
        assert_eq!(down, 0);
    }

    #[test]
    fn v5_is_forward_only_and_preserves_v4_rows() {
        let mut connection = Connection::open_in_memory().expect("in-memory db");
        connection
            .execute_batch(
                "CREATE TABLE schema_migrations (
                    version INTEGER PRIMARY KEY,
                    description TEXT NOT NULL,
                    applied_at TEXT NOT NULL
                );",
            )
            .expect("migrations table");
        connection.execute_batch(V1).expect("v1");
        connection.execute_batch(V2).expect("v2");
        connection.execute_batch(V3).expect("v3");
        connection.execute_batch(V4).expect("v4");
        connection
            .execute(
                "INSERT INTO schema_migrations (version, description, applied_at) VALUES (1, 'initial schema', ?1), (2, 'ontology runtime', ?1), (3, 'resolution bags', ?1), (4, 'playbooks', ?1)",
                params![now().to_rfc3339()],
            )
            .expect("record v1-v4");
        connection
            .execute(
                "INSERT INTO investigations (id, name, description, tags, created_at, updated_at)
                 VALUES ('11111111-1111-4111-8111-111111111111', 'V4 Case', '', '[]', ?1, ?1)",
                params![now().to_rfc3339()],
            )
            .expect("investigation");
        connection
            .execute(
                "INSERT INTO entities (id, investigation_id, seq, kind, value, label, notes, provenance, fields, created_at, updated_at)
                 VALUES ('55555555-5555-4555-8555-555555555555', '11111111-1111-4111-8111-111111111111', 1, 'ip', '192.0.2.1', '', '', 'collected', '[]', ?1, ?1)",
                params![now().to_rfc3339()],
            )
            .expect("entity");
        assert_eq!(current_version(&connection).expect("v4 version"), 4);
        let applied = migrate(&mut connection).expect("applies v5+");
        assert_eq!(applied, 13);
        assert_eq!(
            current_version(&connection).expect("latest"),
            latest_version()
        );
        assert_eq!(migrate(&mut connection).expect("idempotent"), 0);
        let entity_value: String = connection
            .query_row(
                "SELECT value FROM entities WHERE id = '55555555-5555-4555-8555-555555555555'",
                [],
                |row| row.get(0),
            )
            .expect("entity survives");
        assert_eq!(entity_value, "192.0.2.1");
        let count: i64 = connection
            .query_row("SELECT COUNT(*) FROM events", [], |row| row.get(0))
            .expect("empty events");
        assert_eq!(count, 0);
        let down: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM schema_migrations WHERE version > 17",
                [],
                |row| row.get(0),
            )
            .expect("no down migration");
        assert_eq!(down, 0);
    }

    #[test]
    fn v6_is_forward_only_and_preserves_v5_rows() {
        let mut connection = Connection::open_in_memory().expect("in-memory db");
        connection
            .execute_batch(
                "CREATE TABLE schema_migrations (
                    version INTEGER PRIMARY KEY,
                    description TEXT NOT NULL,
                    applied_at TEXT NOT NULL
                );",
            )
            .expect("migrations table");
        connection.execute_batch(V1).expect("v1");
        connection.execute_batch(V2).expect("v2");
        connection.execute_batch(V3).expect("v3");
        connection.execute_batch(V4).expect("v4");
        connection.execute_batch(V5).expect("v5");
        connection
            .execute(
                "INSERT INTO schema_migrations (version, description, applied_at) VALUES (1, 'initial schema', ?1), (2, 'ontology runtime', ?1), (3, 'resolution bags', ?1), (4, 'playbooks', ?1), (5, 'events', ?1)",
                params![now().to_rfc3339()],
            )
            .expect("record v1-v5");
        connection
            .execute(
                "INSERT INTO investigations (id, name, description, tags, created_at, updated_at)
                 VALUES ('11111111-1111-4111-8111-111111111111', 'V5 Case', '', '[]', ?1, ?1)",
                params![now().to_rfc3339()],
            )
            .expect("investigation");
        assert_eq!(current_version(&connection).expect("v5 version"), 5);
        let applied = migrate(&mut connection).expect("applies v6+");
        assert_eq!(applied, 12);
        assert_eq!(
            current_version(&connection).expect("latest"),
            latest_version()
        );
        assert_eq!(migrate(&mut connection).expect("idempotent"), 0);
        let marking: String = connection
            .query_row(
                "SELECT marking FROM investigations WHERE id = '11111111-1111-4111-8111-111111111111'",
                [],
                |row| row.get(0),
            )
            .expect("marking default");
        assert_eq!(marking, "unmarked");
        let name: String = connection
            .query_row(
                "SELECT name FROM investigations WHERE id = '11111111-1111-4111-8111-111111111111'",
                [],
                |row| row.get(0),
            )
            .expect("survives");
        assert_eq!(name, "V5 Case");
        let audit: i64 = connection
            .query_row("SELECT COUNT(*) FROM audit_log", [], |row| row.get(0))
            .expect("empty audit");
        assert_eq!(audit, 0);
    }

    #[test]
    fn v7_is_forward_only_and_preserves_v6_rows() {
        let mut connection = Connection::open_in_memory().expect("in-memory db");
        connection
            .execute_batch(
                "CREATE TABLE schema_migrations (
                    version INTEGER PRIMARY KEY,
                    description TEXT NOT NULL,
                    applied_at TEXT NOT NULL
                );",
            )
            .expect("migrations table");
        connection.execute_batch(V1).expect("v1");
        connection.execute_batch(V2).expect("v2");
        connection.execute_batch(V3).expect("v3");
        connection.execute_batch(V4).expect("v4");
        connection.execute_batch(V5).expect("v5");
        connection.execute_batch(V6).expect("v6");
        connection
            .execute(
                "INSERT INTO schema_migrations (version, description, applied_at) VALUES (1, 'initial schema', ?1), (2, 'ontology runtime', ?1), (3, 'resolution bags', ?1), (4, 'playbooks', ?1), (5, 'events', ?1), (6, 'markings', ?1)",
                params![now().to_rfc3339()],
            )
            .expect("record v1-v6");
        connection
            .execute(
                "INSERT INTO investigations (id, name, description, tags, marking, created_at, updated_at)
                 VALUES ('11111111-1111-4111-8111-111111111111', 'V6 Case', '', '[]', 'unmarked', ?1, ?1)",
                params![now().to_rfc3339()],
            )
            .expect("investigation");
        connection
            .execute(
                "INSERT INTO entities (id, investigation_id, seq, kind, value, label, notes, provenance, fields, created_at, updated_at)
                 VALUES ('55555555-5555-4555-8555-555555555555', '11111111-1111-4111-8111-111111111111', 1, 'domain', 'example.com', '', '', 'analyst', '[]', ?1, ?1)",
                params![now().to_rfc3339()],
            )
            .expect("entity");
        assert_eq!(current_version(&connection).expect("v6 version"), 6);
        let applied = migrate(&mut connection).expect("applies v7+");
        assert_eq!(applied, 11);
        assert_eq!(
            current_version(&connection).expect("latest"),
            latest_version()
        );
        assert_eq!(migrate(&mut connection).expect("idempotent"), 0);
        let name: String = connection
            .query_row(
                "SELECT name FROM investigations WHERE id = '11111111-1111-4111-8111-111111111111'",
                [],
                |row| row.get(0),
            )
            .expect("survives");
        assert_eq!(name, "V6 Case");
        let entity_value: String = connection
            .query_row(
                "SELECT value FROM entities WHERE id = '55555555-5555-4555-8555-555555555555'",
                [],
                |row| row.get(0),
            )
            .expect("entity survives");
        assert_eq!(entity_value, "example.com");
        let count: i64 = connection
            .query_row("SELECT COUNT(*) FROM resolution_rejections", [], |row| {
                row.get(0)
            })
            .expect("empty rejections");
        assert_eq!(count, 0);
        let table: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'resolution_rejections'",
                [],
                |row| row.get(0),
            )
            .expect("table");
        assert_eq!(table, 1);
    }

    #[test]
    fn v8_backfills_search_index_from_existing_v7_rows() {
        let mut connection = Connection::open_in_memory().expect("in-memory db");
        connection
            .execute_batch(
                "CREATE TABLE schema_migrations (
                    version INTEGER PRIMARY KEY,
                    description TEXT NOT NULL,
                    applied_at TEXT NOT NULL
                );",
            )
            .expect("migrations table");
        connection.execute_batch(V1).expect("v1");
        connection.execute_batch(V2).expect("v2");
        connection.execute_batch(V3).expect("v3");
        connection.execute_batch(V4).expect("v4");
        connection.execute_batch(V5).expect("v5");
        connection.execute_batch(V6).expect("v6");
        connection.execute_batch(V7).expect("v7");
        connection
            .execute(
                "INSERT INTO schema_migrations (version, description, applied_at) VALUES (1, 'initial schema', ?1), (2, 'ontology runtime', ?1), (3, 'resolution bags', ?1), (4, 'playbooks', ?1), (5, 'events', ?1), (6, 'markings', ?1), (7, 'rejections', ?1)",
                params![now().to_rfc3339()],
            )
            .expect("record v1-v7");
        let stamp = now().to_rfc3339();
        connection
            .execute(
                "INSERT INTO investigations (id, name, description, tags, marking, created_at, updated_at)
                 VALUES ('11111111-1111-4111-8111-111111111111', 'V7 Case', '', '[]', 'unmarked', ?1, ?1)",
                params![stamp],
            )
            .expect("investigation");
        connection
            .execute(
                "INSERT INTO entities (id, investigation_id, seq, kind, value, label, notes, provenance, fields, created_at, updated_at)
                 VALUES ('55555555-5555-4555-8555-555555555555', '11111111-1111-4111-8111-111111111111', 1, 'domain', 'example.com', 'Example', '', 'analyst', '[]', ?1, ?1)",
                params![stamp],
            )
            .expect("entity");
        connection
            .execute(
                "INSERT INTO sources (id, investigation_id, seq, kind, title, url, retrieved_at, content, fields, notes, provenance)
                 VALUES ('66666666-6666-4666-8666-666666666666', '11111111-1111-4111-8111-111111111111', 1, 'dns', 'DNS example.com', NULL, ?1, 'A 203.0.113.10', '[]', '', 'collected')",
                params![stamp],
            )
            .expect("source");
        connection
            .execute(
                "INSERT INTO findings (id, investigation_id, seq, page_id, title, details, confidence, provenance, created_at, updated_at)
                 VALUES ('77777777-7777-4777-8777-777777777777', '11111111-1111-4111-8111-111111111111', 1, NULL, 'Finding example.com', 'details', 'medium', 'analyst', ?1, ?1)",
                params![stamp],
            )
            .expect("finding");
        connection
            .execute(
                "INSERT INTO notes (id, investigation_id, seq, page_id, body, provenance, created_at, updated_at)
                 VALUES ('88888888-8888-4888-8888-888888888888', '11111111-1111-4111-8111-111111111111', 1, NULL, 'Note about example.com', 'analyst', ?1, ?1)",
                params![stamp],
            )
            .expect("note");
        connection
            .execute(
                "INSERT INTO events (id, investigation_id, seq, kind, title, description, started_at, provenance, fields, created_at)
                 VALUES ('99999999-9999-4999-8999-999999999999', '11111111-1111-4111-8111-111111111111', 1, 'observed', 'Event example.com', 'desc', ?1, 'analyst', '[]', ?1)",
                params![stamp],
            )
            .expect("event");
        assert_eq!(current_version(&connection).expect("v7 version"), 7);
        let applied = migrate(&mut connection).expect("applies v8+");
        assert_eq!(applied, 10);
        assert_eq!(
            current_version(&connection).expect("latest"),
            latest_version()
        );
        assert_eq!(migrate(&mut connection).expect("idempotent"), 0);
        let indexed: i64 = connection
            .query_row("SELECT COUNT(*) FROM search_index", [], |row| row.get(0))
            .expect("backfill count");
        assert_eq!(indexed, 5);
        let matched: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM search_index WHERE search_index MATCH '\"example.com\"*'",
                [],
                |row| row.get(0),
            )
            .expect("match");
        assert!(matched >= 1, "backfilled rows must be searchable");
        let kinds: i64 = connection
            .query_row("SELECT COUNT(DISTINCT kind) FROM search_index", [], |row| {
                row.get(0)
            })
            .expect("kinds");
        assert_eq!(kinds, 5);
    }

    #[test]
    fn v9_backfills_property_assertions_from_existing_v8_fields() {
        let mut connection = Connection::open_in_memory().expect("in-memory db");
        connection
            .execute_batch(
                "CREATE TABLE schema_migrations (
                    version INTEGER PRIMARY KEY,
                    description TEXT NOT NULL,
                    applied_at TEXT NOT NULL
                );",
            )
            .expect("migrations table");
        connection.execute_batch(V1).expect("v1");
        connection.execute_batch(V2).expect("v2");
        connection.execute_batch(V3).expect("v3");
        connection.execute_batch(V4).expect("v4");
        connection.execute_batch(V5).expect("v5");
        connection.execute_batch(V6).expect("v6");
        connection.execute_batch(V7).expect("v7");
        connection.execute_batch(V8).expect("v8");
        connection
            .execute(
                "INSERT INTO schema_migrations (version, description, applied_at) VALUES (1, 'initial schema', ?1), (2, 'ontology runtime', ?1), (3, 'resolution bags', ?1), (4, 'playbooks', ?1), (5, 'events', ?1), (6, 'markings', ?1), (7, 'rejections', ?1), (8, 'fts', ?1)",
                params![now().to_rfc3339()],
            )
            .expect("record v1-v8");
        let stamp = now().to_rfc3339();
        connection
            .execute(
                "INSERT INTO investigations (id, name, description, tags, marking, created_at, updated_at)
                 VALUES ('11111111-1111-4111-8111-111111111111', 'V8 Case', '', '[]', 'unmarked', ?1, ?1)",
                params![stamp],
            )
            .expect("investigation");
        connection
            .execute(
                "INSERT INTO sources (id, investigation_id, seq, kind, title, url, retrieved_at, content, fields, notes, provenance)
                 VALUES ('66666666-6666-4666-8666-666666666666', '11111111-1111-4111-8111-111111111111', 1, 'dns', 'DNS', NULL, ?1, '', '[]', '', 'collected')",
                params![stamp],
            )
            .expect("source");
        connection
            .execute(
                "INSERT INTO entities (id, investigation_id, seq, kind, value, label, notes, provenance, fields, created_at, updated_at)
                 VALUES ('55555555-5555-4555-8555-555555555555', '11111111-1111-4111-8111-111111111111', 1, 'domain', 'example.com', '', '', 'collected', ?2, ?1, ?1)",
                params![stamp, r#"[["registrar","Example"],["asn","AS64500"],["registrar","Other"]]"#],
            )
            .expect("entity");
        connection
            .execute(
                "INSERT INTO entity_sources (entity_id, source_id) VALUES ('55555555-5555-4555-8555-555555555555', '66666666-6666-4666-8666-666666666666')",
                [],
            )
            .expect("entity source");
        assert_eq!(current_version(&connection).expect("v8 version"), 8);
        let applied = migrate(&mut connection).expect("applies v9+");
        assert_eq!(applied, 9);
        assert_eq!(
            current_version(&connection).expect("latest"),
            latest_version()
        );
        assert_eq!(migrate(&mut connection).expect("idempotent"), 0);
        let count: i64 = connection
            .query_row("SELECT COUNT(*) FROM property_assertions", [], |row| {
                row.get(0)
            })
            .expect("count");
        assert_eq!(count, 2, "duplicate keys collapse to last value");
        let registrar: (String, String, Option<String>, Option<String>) = connection
            .query_row(
                "SELECT value, provenance, source_id, superseded_at FROM property_assertions
                 WHERE entity_id = '55555555-5555-4555-8555-555555555555' AND key = 'registrar'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .expect("registrar");
        assert_eq!(registrar.0, "Other");
        assert_eq!(registrar.1, "collected");
        assert_eq!(
            registrar.2.as_deref(),
            Some("66666666-6666-4666-8666-666666666666")
        );
        assert!(registrar.3.is_none());
        let asn: String = connection
            .query_row(
                "SELECT value FROM property_assertions
                 WHERE entity_id = '55555555-5555-4555-8555-555555555555' AND key = 'asn'",
                [],
                |row| row.get(0),
            )
            .expect("asn");
        assert_eq!(asn, "AS64500");
    }

    #[test]
    fn v10_backfills_audit_hash_chain_from_existing_v9_rows() {
        let mut connection = Connection::open_in_memory().expect("in-memory db");
        connection
            .execute_batch(
                "CREATE TABLE schema_migrations (
                    version INTEGER PRIMARY KEY,
                    description TEXT NOT NULL,
                    applied_at TEXT NOT NULL
                );",
            )
            .expect("migrations table");
        for (version, description, sql) in &MIGRATIONS[..9] {
            connection.execute_batch(sql).expect("migration sql");
            connection
                .execute(
                    "INSERT INTO schema_migrations (version, description, applied_at) VALUES (?1, ?2, ?3)",
                    params![version, description, now().to_rfc3339()],
                )
                .expect("record");
        }
        assert_eq!(current_version(&connection).expect("v9"), 9);
        let stamp = now().to_rfc3339();
        connection
            .execute(
                "INSERT INTO investigations (id, name, description, tags, marking, created_at, updated_at)
                 VALUES ('11111111-1111-4111-8111-111111111111', 'V9 Case', '', '[]', 'unmarked', ?1, ?1)",
                params![stamp],
            )
            .expect("investigation");
        connection
            .execute(
                "INSERT INTO audit_log (id, investigation_id, seq, kind, actor, machine, occurred_at, summary, details, target_ids)
                 VALUES ('aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa', '11111111-1111-4111-8111-111111111111', 1, 'export', 'analyst', 'lab', ?1, 'first', '[]', '[]')",
                params![stamp],
            )
            .expect("audit 1");
        connection
            .execute(
                "INSERT INTO audit_log (id, investigation_id, seq, kind, actor, machine, occurred_at, summary, details, target_ids)
                 VALUES ('bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb', '11111111-1111-4111-8111-111111111111', 2, 'export', 'analyst', 'lab', ?1, 'second', '[]', '[]')",
                params![stamp],
            )
            .expect("audit 2");
        let applied = migrate(&mut connection).expect("applies v10+");
        assert_eq!(applied, 8);
        assert_eq!(
            current_version(&connection).expect("latest"),
            latest_version()
        );
        assert_eq!(migrate(&mut connection).expect("idempotent"), 0);
        let rows: Vec<(String, String)> = connection
            .prepare("SELECT prev_hash, hash FROM audit_log ORDER BY seq")
            .expect("prepare")
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .expect("query")
            .collect::<rusqlite::Result<_>>()
            .expect("rows");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].0, crate::model::AUDIT_CHAIN_GENESIS);
        assert!(!rows[0].1.is_empty());
        assert_eq!(rows[1].0, rows[0].1);
        assert!(!rows[1].1.is_empty());
        let trigger_count: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'trigger' AND name IN ('audit_log_no_update', 'audit_log_no_delete')",
                [],
                |row| row.get(0),
            )
            .expect("triggers");
        assert_eq!(trigger_count, 2);
    }

    #[test]
    fn schema_contains_core_tables() {
        let mut connection = Connection::open_in_memory().expect("in-memory db");
        migrate(&mut connection).expect("migrates");
        let expected = [
            "investigations",
            "pages",
            "sources",
            "findings",
            "entities",
            "relationships",
            "link_types",
            "jobs",
            "agent_runs",
            "resolutions",
            "playbook_runs",
            "automations",
            "events",
            "event_entities",
            "audit_log",
            "investigation_members",
            "resolution_rejections",
            "search_index",
            "property_assertions",
            "hypotheses",
            "hypothesis_evidence",
            "saved_views",
            "ontology_schemas",
        ];
        for table in expected {
            let count: i64 = connection
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                    params![table],
                    |row| row.get(0),
                )
                .expect("query");
            assert_eq!(count, 1, "table {table} exists");
        }
    }

    #[test]
    fn v11_adds_hypothesis_tables_from_existing_v10() {
        let mut connection = Connection::open_in_memory().expect("in-memory db");
        connection
            .execute_batch(
                "CREATE TABLE schema_migrations (
                    version INTEGER PRIMARY KEY,
                    description TEXT NOT NULL,
                    applied_at TEXT NOT NULL
                );",
            )
            .expect("migrations table");
        for (version, description, sql) in &MIGRATIONS[..10] {
            connection.execute_batch(sql).expect("migration sql");
            if *version == 10 {
                connection
                    .execute_batch(V10_AUDIT_TRIGGERS)
                    .expect("v10 triggers");
            }
            connection
                .execute(
                    "INSERT INTO schema_migrations (version, description, applied_at) VALUES (?1, ?2, ?3)",
                    params![version, description, now().to_rfc3339()],
                )
                .expect("record");
        }
        assert_eq!(current_version(&connection).expect("v10"), 10);
        let applied = migrate(&mut connection).expect("applies later versions");
        assert_eq!(applied, 7);
        assert_eq!(
            current_version(&connection).expect("latest"),
            latest_version()
        );
        assert_eq!(migrate(&mut connection).expect("idempotent"), 0);
        let stamp = now().to_rfc3339();
        connection
            .execute(
                "INSERT INTO investigations (id, name, description, tags, marking, created_at, updated_at)
                 VALUES ('11111111-1111-4111-8111-111111111111', 'V11 Case', '', '[]', 'unmarked', ?1, ?1)",
                params![stamp],
            )
            .expect("investigation");
        connection
            .execute(
                "INSERT INTO hypotheses (id, investigation_id, seq, title, statement, status, marking, provenance, created_at, updated_at)
                 VALUES ('aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa', '11111111-1111-4111-8111-111111111111', 1, 'H1', '', 'open', 'unmarked', 'analyst', ?1, ?1)",
                params![stamp],
            )
            .expect("hypothesis");
        connection
            .execute(
                "INSERT INTO sources (id, investigation_id, seq, kind, title, url, retrieved_at, content, fields, notes, provenance)
                 VALUES ('bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb', '11111111-1111-4111-8111-111111111111', 1, 'http', 'S1', NULL, ?1, '', '[]', '', 'collected')",
                params![stamp],
            )
            .expect("source");
        connection
            .execute(
                "INSERT INTO hypothesis_evidence (id, investigation_id, hypothesis_id, evidence_kind, evidence_id, stance, weight, rationale, provenance, created_at)
                 VALUES ('cccccccc-cccc-4ccc-8ccc-cccccccccccc', '11111111-1111-4111-8111-111111111111', 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa', 'source', 'bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb', 'supports', 'medium', '', 'analyst', ?1)",
                params![stamp],
            )
            .expect("link");
        let indexed: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM search_index WHERE kind = 'hypothesis'",
                [],
                |row| row.get(0),
            )
            .expect("fts");
        assert_eq!(indexed, 1);
    }

    #[test]
    fn v12_adds_validity_columns_from_existing_v11() {
        let mut connection = Connection::open_in_memory().expect("in-memory db");
        connection
            .execute_batch(
                "CREATE TABLE schema_migrations (
                    version INTEGER PRIMARY KEY,
                    description TEXT NOT NULL,
                    applied_at TEXT NOT NULL
                );",
            )
            .expect("migrations table");
        for (version, description, sql) in &MIGRATIONS[..11] {
            connection.execute_batch(sql).expect("migration sql");
            if *version == 10 {
                connection
                    .execute_batch(V10_AUDIT_TRIGGERS)
                    .expect("v10 triggers");
            }
            connection
                .execute(
                    "INSERT INTO schema_migrations (version, description, applied_at) VALUES (?1, ?2, ?3)",
                    params![version, description, now().to_rfc3339()],
                )
                .expect("record");
        }
        assert_eq!(current_version(&connection).expect("v11"), 11);
        let applied = migrate(&mut connection).expect("applies v12+");
        assert_eq!(applied, 6);
        assert_eq!(
            current_version(&connection).expect("latest"),
            latest_version()
        );
        assert_eq!(migrate(&mut connection).expect("idempotent"), 0);
        for (table, column) in [
            ("relationships", "valid_from"),
            ("relationships", "valid_to"),
            ("property_assertions", "valid_from"),
            ("property_assertions", "valid_to"),
        ] {
            let count: i64 = connection
                .query_row(
                    "SELECT COUNT(*) FROM pragma_table_info(?1) WHERE name = ?2",
                    params![table, column],
                    |row| row.get(0),
                )
                .expect("pragma");
            assert_eq!(count, 1, "{table}.{column}");
        }
        let index_count: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'index'
                 AND name IN (
                    'relationships_investigation_validity',
                    'property_assertions_investigation_validity'
                 )",
                [],
                |row| row.get(0),
            )
            .expect("indexes");
        assert_eq!(index_count, 2);
    }

    #[test]
    fn v13_adds_admiralty_columns_from_existing_v12() {
        let mut connection = Connection::open_in_memory().expect("in-memory db");
        connection
            .execute_batch(
                "CREATE TABLE schema_migrations (
                    version INTEGER PRIMARY KEY,
                    description TEXT NOT NULL,
                    applied_at TEXT NOT NULL
                );",
            )
            .expect("migrations table");
        for (version, description, sql) in &MIGRATIONS[..12] {
            connection.execute_batch(sql).expect("migration sql");
            if *version == 10 {
                connection
                    .execute_batch(V10_AUDIT_TRIGGERS)
                    .expect("v10 triggers");
            }
            connection
                .execute(
                    "INSERT INTO schema_migrations (version, description, applied_at) VALUES (?1, ?2, ?3)",
                    params![version, description, now().to_rfc3339()],
                )
                .expect("record");
        }
        assert_eq!(current_version(&connection).expect("v12"), 12);
        let applied = migrate(&mut connection).expect("applies v13+");
        assert_eq!(applied, 5);
        assert_eq!(
            current_version(&connection).expect("latest"),
            latest_version()
        );
        assert_eq!(migrate(&mut connection).expect("idempotent"), 0);
        for (table, column) in [
            ("sources", "admiralty"),
            ("findings", "admiralty"),
            ("property_assertions", "admiralty"),
        ] {
            let count: i64 = connection
                .query_row(
                    "SELECT COUNT(*) FROM pragma_table_info(?1) WHERE name = ?2",
                    params![table, column],
                    |row| row.get(0),
                )
                .expect("pragma");
            assert_eq!(count, 1, "{table}.{column}");
        }
    }

    #[test]
    fn v14_adds_saved_views_from_existing_v13() {
        let mut connection = Connection::open_in_memory().expect("in-memory db");
        connection
            .execute_batch(
                "CREATE TABLE schema_migrations (
                    version INTEGER PRIMARY KEY,
                    description TEXT NOT NULL,
                    applied_at TEXT NOT NULL
                );",
            )
            .expect("migrations table");
        for (version, description, sql) in &MIGRATIONS[..13] {
            connection.execute_batch(sql).expect("migration sql");
            if *version == 10 {
                connection
                    .execute_batch(V10_AUDIT_TRIGGERS)
                    .expect("v10 triggers");
            }
            connection
                .execute(
                    "INSERT INTO schema_migrations (version, description, applied_at) VALUES (?1, ?2, ?3)",
                    params![version, description, now().to_rfc3339()],
                )
                .expect("record");
        }
        assert_eq!(current_version(&connection).expect("v13"), 13);
        let applied = migrate(&mut connection).expect("applies v14+");
        assert_eq!(applied, 4);
        assert_eq!(
            current_version(&connection).expect("latest"),
            latest_version()
        );
        assert_eq!(migrate(&mut connection).expect("idempotent"), 0);
        let table: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'saved_views'",
                [],
                |row| row.get(0),
            )
            .expect("table");
        assert_eq!(table, 1);
        for column in [
            "id",
            "investigation_id",
            "name",
            "description",
            "query",
            "default_max_marking",
            "created_at",
            "updated_at",
        ] {
            let count: i64 = connection
                .query_row(
                    "SELECT COUNT(*) FROM pragma_table_info('saved_views') WHERE name = ?1",
                    params![column],
                    |row| row.get(0),
                )
                .expect("pragma");
            assert_eq!(count, 1, "saved_views.{column}");
        }
        let sql: String = connection
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'saved_views'",
                [],
                |row| row.get(0),
            )
            .expect("table sql");
        assert!(
            sql.to_ascii_uppercase()
                .contains("UNIQUE (INVESTIGATION_ID, NAME COLLATE NOCASE)"),
            "V14 must enforce case-insensitive name uniqueness: {sql}"
        );
    }

    #[test]
    fn v15_adds_ontology_schemas_from_existing_v14() {
        let mut connection = Connection::open_in_memory().expect("in-memory db");
        connection
            .execute_batch(
                "CREATE TABLE schema_migrations (
                    version INTEGER PRIMARY KEY,
                    description TEXT NOT NULL,
                    applied_at TEXT NOT NULL
                );",
            )
            .expect("migrations table");
        for (version, description, sql) in &MIGRATIONS[..14] {
            connection.execute_batch(sql).expect("migration sql");
            if *version == 10 {
                connection
                    .execute_batch(V10_AUDIT_TRIGGERS)
                    .expect("v10 triggers");
            }
            connection
                .execute(
                    "INSERT INTO schema_migrations (version, description, applied_at) VALUES (?1, ?2, ?3)",
                    params![version, description, now().to_rfc3339()],
                )
                .expect("record");
        }
        assert_eq!(current_version(&connection).expect("v14"), 14);
        let applied = migrate(&mut connection).expect("applies v15");
        assert_eq!(applied, 3);
        assert_eq!(
            current_version(&connection).expect("latest"),
            latest_version()
        );
        assert_eq!(migrate(&mut connection).expect("idempotent"), 0);
        let table: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'ontology_schemas'",
                [],
                |row| row.get(0),
            )
            .expect("table");
        assert_eq!(table, 1);
        for column in ["investigation_id", "schema_json", "updated_at"] {
            let count: i64 = connection
                .query_row(
                    "SELECT COUNT(*) FROM pragma_table_info('ontology_schemas') WHERE name = ?1",
                    params![column],
                    |row| row.get(0),
                )
                .expect("pragma");
            assert_eq!(count, 1, "ontology_schemas.{column}");
        }
        let sql: String = connection
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'ontology_schemas'",
                [],
                |row| row.get(0),
            )
            .expect("table sql");
        assert!(
            sql.to_ascii_uppercase()
                .contains("REFERENCES INVESTIGATIONS"),
            "V15 must FK to investigations: {sql}"
        );
    }

    #[test]
    fn v16_adds_watch_rules_and_alerts_from_existing_v15() {
        let mut connection = Connection::open_in_memory().expect("in-memory db");
        connection
            .execute_batch(
                "CREATE TABLE schema_migrations (
                    version INTEGER PRIMARY KEY,
                    description TEXT NOT NULL,
                    applied_at TEXT NOT NULL
                );",
            )
            .expect("migrations table");
        for (version, description, sql) in &MIGRATIONS[..15] {
            connection.execute_batch(sql).expect("migration sql");
            if *version == 10 {
                connection
                    .execute_batch(V10_AUDIT_TRIGGERS)
                    .expect("v10 triggers");
            }
            connection
                .execute(
                    "INSERT INTO schema_migrations (version, description, applied_at) VALUES (?1, ?2, ?3)",
                    params![version, description, now().to_rfc3339()],
                )
                .expect("record");
        }
        assert_eq!(current_version(&connection).expect("v15"), 15);
        let applied = migrate(&mut connection).expect("applies v16");
        assert_eq!(applied, 2);
        assert_eq!(
            current_version(&connection).expect("latest"),
            latest_version()
        );
        assert_eq!(migrate(&mut connection).expect("idempotent"), 0);
        for table in ["watch_rules", "alerts"] {
            let count: i64 = connection
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
                    params![table],
                    |row| row.get(0),
                )
                .expect("table");
            assert_eq!(count, 1, "{table}");
            let sql: String = connection
                .query_row(
                    "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = ?1",
                    params![table],
                    |row| row.get(0),
                )
                .expect("table sql");
            assert!(
                sql.to_ascii_uppercase()
                    .contains("REFERENCES INVESTIGATIONS"),
                "V16 {table} must FK to investigations: {sql}"
            );
            assert!(
                sql.to_ascii_uppercase().contains("ON DELETE CASCADE"),
                "V16 {table} must cascade deletes: {sql}"
            );
        }
        for column in [
            "id",
            "investigation_id",
            "name",
            "severity",
            "condition_json",
            "enabled",
            "max_marking",
            "created_at",
            "updated_at",
        ] {
            let count: i64 = connection
                .query_row(
                    "SELECT COUNT(*) FROM pragma_table_info('watch_rules') WHERE name = ?1",
                    params![column],
                    |row| row.get(0),
                )
                .expect("pragma");
            assert_eq!(count, 1, "watch_rules.{column}");
        }
        for column in [
            "id",
            "investigation_id",
            "rule_id",
            "fingerprint",
            "status",
            "provenance",
        ] {
            let count: i64 = connection
                .query_row(
                    "SELECT COUNT(*) FROM pragma_table_info('alerts') WHERE name = ?1",
                    params![column],
                    |row| row.get(0),
                )
                .expect("pragma");
            assert_eq!(count, 1, "alerts.{column}");
        }
    }

    #[test]
    fn v17_adds_entity_merges_from_existing_v16() {
        let mut connection = Connection::open_in_memory().expect("in-memory db");
        connection
            .execute_batch(
                "CREATE TABLE schema_migrations (
                    version INTEGER PRIMARY KEY,
                    description TEXT NOT NULL,
                    applied_at TEXT NOT NULL
                );",
            )
            .expect("migrations table");
        for (version, description, sql) in &MIGRATIONS[..16] {
            connection.execute_batch(sql).expect("migration sql");
            if *version == 10 {
                connection
                    .execute_batch(V10_AUDIT_TRIGGERS)
                    .expect("v10 triggers");
            }
            connection
                .execute(
                    "INSERT INTO schema_migrations (version, description, applied_at) VALUES (?1, ?2, ?3)",
                    params![version, description, now().to_rfc3339()],
                )
                .expect("record");
        }
        let stamp = now().to_rfc3339();
        connection
            .execute(
                "INSERT INTO investigations (id, name, description, tags, marking, created_at, updated_at)
                 VALUES ('11111111-1111-4111-8111-111111111111', 'V17 Case', '', '[]', 'unmarked', ?1, ?1)",
                params![stamp],
            )
            .expect("seed investigation");
        connection
            .execute(
                "INSERT INTO entities (
                    id, investigation_id, seq, kind, value, label, notes, provenance, fields, created_at, updated_at
                 ) VALUES (
                    '22222222-2222-4222-8222-222222222222',
                    '11111111-1111-4111-8111-111111111111',
                    1, 'domain', 'example.com', '', '', 'collected', '[]', ?1, ?1
                 )",
                params![stamp],
            )
            .expect("seed entity");
        assert_eq!(current_version(&connection).expect("v16"), 16);
        let applied = migrate(&mut connection).expect("applies v17");
        assert_eq!(applied, 1);
        assert_eq!(
            current_version(&connection).expect("latest"),
            latest_version()
        );
        assert_eq!(migrate(&mut connection).expect("idempotent"), 0);
        let table: i64 = connection
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'entity_merges'",
                [],
                |row| row.get(0),
            )
            .expect("table");
        assert_eq!(table, 1);
        for column in [
            "id",
            "investigation_id",
            "kept_entity_id",
            "absorbed_entity_id",
            "absorbed_entity_json",
            "repointed_state_json",
            "reason",
            "merged_by",
            "merged_at",
            "unmerged_at",
            "unmerged_by",
            "unmerge_reason",
        ] {
            let count: i64 = connection
                .query_row(
                    "SELECT COUNT(*) FROM pragma_table_info('entity_merges') WHERE name = ?1",
                    params![column],
                    |row| row.get(0),
                )
                .expect("pragma");
            assert_eq!(count, 1, "entity_merges.{column}");
        }
        let sql: String = connection
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'entity_merges'",
                [],
                |row| row.get(0),
            )
            .expect("table sql");
        assert!(
            sql.to_ascii_uppercase()
                .contains("REFERENCES INVESTIGATIONS"),
            "V17 must FK to investigations: {sql}"
        );
        assert!(
            sql.to_ascii_uppercase().contains("ON DELETE CASCADE"),
            "V17 must cascade deletes: {sql}"
        );
        let preserved: i64 = connection
            .query_row("SELECT COUNT(*) FROM entities", [], |row| row.get(0))
            .expect("entities");
        assert_eq!(preserved, 1, "V16→V17 must preserve existing entity rows");
    }
}
