# Database tables

os-int keeps structured records in one SQLite file, `os-int.sqlite3`, in the data directory. Raw HTTP bodies, reports, agent context packs, and repository clones live as files under `investigations/<uuid>/` and are referenced by a relative path. `os-int config` prints both locations.

This page is the map of those tables. The column list that ships starts at `V1` in [`src/storage/migrations.rs`](../src/storage/migrations.rs). `V2` adds Action audit (`proposals.decided_by`) and the per-investigation `link_types` catalog. `V3` adds `resolutions` (canonical + constituents, reversible property/source writes). `V4` adds `playbook_runs` and `automations` (local workbench rows; not exported). `V5` adds `events` and `event_entities` (first-class instants and intervals). `V6` adds `investigations.marking`, append-only `audit_log`, and `investigation_members`. `V7` adds `resolution_rejections` (persisted not-same entity pairs; local workbench rows, not exported). `V8` adds the derived FTS5 virtual table `search_index` (entities, sources, findings, notes, events) with sync triggers and a backfill; it is not part of the archive. `V9` adds `property_assertions` (per-property provenance and supersede history) with a V8→V9 backfill from `entities.fields`; the fields column remains the deterministic projection. `V10` adds `audit_log.prev_hash` / `audit_log.hash` (per-investigation SHA-256 chain, genesis `GENESIS`) with update/delete immutability triggers that still allow investigation `ON DELETE CASCADE`. `V11` adds `hypotheses` and `hypothesis_evidence` (competing hypotheses / ACH) with FTS triggers for hypotheses. `V12` adds nullable bi-temporal `valid_from` / `valid_to` on `relationships` and `property_assertions` (plus `(investigation_id, valid_from, valid_to)` indexes). `V13` adds nullable NATO Admiralty `admiralty` text (`A1`‥`F6`) on `sources`, `findings`, and `property_assertions`. `V14` adds `saved_views` (named OQL queries with optional `default_max_marking`; exported as Format-5 additive `data.saved_views`). `V15` adds `ontology_schemas` (one JSON ontology schema document per investigation; exported as Format-5 additive `data.ontology_schema`). `V16` adds `watch_rules` and `alerts` (declarative passive watchlists with deterministic analytical alerts; exported as Format-5 additive `data.watch_rules` / `data.alerts`). `V17` adds `entity_merges` (immutable pairwise merge ledger for transactional safe unmerge; local workbench table, not archived; Format 5 unchanged). Migrations are append-only: add a new version, and do not edit a migration that has already shipped.

Every investigation-scoped table has:

| Column | Role |
| --- | --- |
| `id` | UUID primary key. Stable across export and import. |
| `investigation_id` | Owning investigation. Deleted with the investigation (`ON DELETE CASCADE`). |
| `seq` | Per-investigation sequence number. This is the short reference (`S-12` is `seq = 12` on `sources`). |

`seq` is unique per table per investigation. Short references are not unique across tables: `S-1` and `E-1` are different records.

## Tables

| Table | What a row is |
| --- | --- |
| `investigations` | One case. `name` is unique, case-insensitively. `description` is the report's executive summary. `tags` is a JSON array. `marking` is `unmarked` or a `tlp:*` key (default `unmarked`). |
| `pages` | A subject you are working: title, page kind, optional canonical target, notes, and the primary entity. |
| `entities` | A normalized identifier. Unique on `(investigation_id, kind, value)`, so `Example.COM.` and `example.com` are one row. |
| `sources` | One observation: kind, title, URL, retrieval time, collector id, content hash, relative snapshot path, sanitized text, and a JSON field list. |
| `findings` | A claim: title, details, confidence, provenance. |
| `finding_sources` | Sources cited by a finding. |
| `entity_sources` | Sources that support an entity. |
| `relationships` | A directed edge: `from_id`, `to_id`, snake_case `kind`, provenance, confidence, optional `valid_from` / `valid_to` (inclusive valid-time window; both NULL = always valid). Unique on `(from_id, kind, to_id)`. |
| `relationship_sources` | Sources that support a relationship. |
| `page_entities` | Entities that appear on a page. |
| `notes` | A standalone note with its own provenance. Page notes are the `notes` column on `pages`, not a row here. |
| `artifacts` | A file in the investigation directory: kind, relative path, MIME type, size, SHA-256. |
| `timeline_events` | Something that happened at `occurred_at` (a registration date, a certificate expiry, an observation change). Short ref `T-n`. |
| `events` | First-class Event objects: `started_at`, optional `ended_at`, kind, title, provenance, fields. Unique on `(investigation_id, kind, started_at, title)`. Short ref `C-n`. |
| `event_entities` | Entities linked to an Event. |
| `jobs` | One background task: collector, tool, agent call, or report. Arguments stored here are redacted. |
| `agent_runs` | One question and the agent's response, including the thread id used for follow-ups. |
| `proposals` | One structured action an agent suggested. `status` stays pending until you accept or reject it. `decided_at` / `decided_by` record who and when (local user for now). |
| `link_types` | First-seen relationship verbs in an investigation. Built-in catalog metadata is copied; custom snake_case verbs are stored with an empty description. Rebuilt from `relationships` on import. Not part of the archive. |
| `resolutions` | One merge bag: canonical entity, constituent UUIDs, status (`active` / `unresolved`), actor, reason, property writes, and source citations copied onto the canonical. Constituent entity rows are not deleted. `canonical_id` is a real foreign key. `constituent_ids` is a JSON array of UUIDs, so SQLite / `PRAGMA foreign_key_check` / `os-int doctor` cannot see orphans inside it. |
| `entity_merges` | Immutable pairwise merge ledger (V17). One row per absorbed constituent: kept/absorbed ids, absorbed entity JSON snapshot, repointed-state JSON (resolution id, attributed property/source writes, reparented assertion ids, aliases), actor timestamps, and optional unmerge metadata. Rows are never deleted; unmerge sets `unmerged_at` / `unmerged_by` / `unmerge_reason`. Local like `resolution_rejections`; not exported. |
| `resolution_rejections` | Analyst not-same decision for one entity pair. `entity_a < entity_b` (CHECK + Rust canonicalization). Primary key `(investigation_id, entity_a, entity_b)`. Optional `reason`. Local like `playbook_runs`; not exported. Suppresses matching resolution suggestions. |
| `ui_state` | Small key/value pairs: the last investigation, and per-investigation view, page, entity, and agent thread. `scope` is `global` or an investigation id. |
| `playbook_runs` | One playbook execution. Local workbench chrome, like `ui_state`. Not exported. |
| `automations` | Watch-set rows: playbook id, seed, last digest, optional interval. Local; not exported. |
| `audit_log` | Append-only governance events (merge, accept, playbook, export, marking, membership). Short ref `L-n`. `prev_hash` / `hash` form a per-investigation SHA-256 chain. `UPDATE` and direct `DELETE` are refused by triggers while the investigation exists. Rows are removed only when the owner deletes the investigation (`ON DELETE CASCADE`). |
| `investigation_members` | `user_id` + `role` (`owner` / `analyst` / `reader`). Empty means single-user owner. |
| `search_index` | FTS5 virtual table (V8). Derived local index: `investigation_id`, `kind`, `item_id`, `seq` (all `UNINDEXED`), plus searchable `title` and `body`. Tokenizer `unicode61` with `tokenchars '-_@.:'` so hostnames, emails, IPs, and handles stay single tokens. Kept in sync by `AFTER INSERT` / `UPDATE` / `DELETE` triggers on the five content tables, plus an investigation `DELETE` trigger that clears orphans when cascading deletes do not fire row DELETE triggers. Not exported; import rebuilds it via those triggers. |
| `property_assertions` | One asserted property value with provenance, confidence, optional `source_id`, `asserted_by` / `asserted_at`, optional `superseded_at` / `superseded_by`, and optional `valid_from` / `valid_to`. Indexes on `(entity_id, key, superseded_at)`, `(investigation_id, entity_id)`, and `(investigation_id, valid_from, valid_to)`. Exported as `data.property_assertions` (archive format 5; validity fields are additive). |
| `hypotheses` | Competing hypothesis for ACH. Short ref `H-n`. Status is `open` / `supported` / `refuted` / `archived`. Optional TLP `marking`. Exported as `data.hypotheses` (Format 5 additive; `#[serde(default)]`). |
| `hypothesis_evidence` | Link from a hypothesis to a source/finding/entity/event/note with stance (`supports` / `refutes` / `neutral`) and weight (`low` / `medium` / `high`). Unique on `(hypothesis_id, evidence_kind, evidence_id)`. Exported as `data.hypothesis_evidence`. |
| `saved_views` | Named OQL query text per investigation. Unique on `(investigation_id, name)`. Optional `default_max_marking`. Exported as `data.saved_views` (Format 5 additive; `#[serde(default, skip_serializing_if = "Vec::is_empty")]`). |
| `ontology_schemas` | Optional per-investigation ontology schema JSON (`mode`, object types, link types). Primary key `investigation_id`. Exported as `data.ontology_schema` (Format 5 additive; `#[serde(default, skip_serializing_if = "Option::is_none")]`). |
| `watch_rules` | Declarative passive watch conditions per investigation (OQL / schema / bridges / cycles / cross-case pivot). Optional `max_marking` ceiling. Exported as `data.watch_rules` (Format 5 additive). |
| `alerts` | Deterministic analytical alerts from watch evaluation. Indexed on `(investigation_id, status)` and `(rule_id, fingerprint)`. Provenance is always `analytical`. Exported as `data.alerts` (Format 5 additive). |

## How a collection lands

Collectors, file ingest, and external sidecars do not write these tables. They return an `EvidenceBatch`. `storage::apply` writes the batch in one transaction:

1. Insert sources. A source with the same collector, title, URL, and content hash is marked seen again instead of inserted (`find_duplicate_source`).
2. Upsert entities on `(kind, canonical value)` and attach them to the page.
3. Upsert relationships on `(from, kind, to)` and record the supporting source.
4. Sync collected findings: a `missing` or `review` diagnostic is stored, and a later `present` reading clears that finding.
5. When the content hash of a prior observation changed, insert a timeline log row of kind `changed` and a first-class Event with `change_intelligence=observation_hash`. New collected diagnostics and clears also promote Events (`diagnostic_open` / `diagnostic_clear`).
6. Insert batch `events` (instants or intervals) and link `event_entities`.

## Provenance and confidence

`provenance` is one of `collected`, `external`, `analyst`, `analytical`, `agent`. `confidence` is one of `unknown`, `low`, `medium`, `high`, `confirmed`. Both are stored as those words. The workbench shows provenance as a glyph plus badge (`● COL`, `◇ EXT`, `✎ ANL`, `◆ AI`; ASCII: `C X A *`). Watch alerts always use `analytical` (`ANL`).

## Graph queries

Search Around does not add a table. `Store::search_around` loads the investigation snapshot and runs `model::search_around` over `entities` and `relationships`. Facet counts are derived from that result. Render caps live in the query, not in SQLite.

## Full-text search

Case-wide text search uses `search_index` (`Store::search_case`). User input is tokenized and quoted in `model::fts` before `MATCH`, so FTS operators and punctuation cannot raise a syntax error. Results are ordered by BM25, then `kind`, then `item_id`, with opaque cursor pagination. Format-4/5 archives stay compatible: `search_index` is never archived and is repopulated automatically on import.

## Export

`os-int export` writes `investigation.osint.json` plus a `files/` tree. The JSON document's `data` object is the same shape as `InvestigationData`: the investigation and the rows above, with paths still relative. Import rejects an archive whose investigation id is already present unless you pass `--rename`.

Format name: `os-int-investigation`. Format version: `5` (`exchange::FORMAT_VERSION`). Version 2 added `data.resolutions`. Version 3 added `data.events`. Version 4 added `investigation.marking`, `data.audit`, and `data.members`. Version 5 adds `data.property_assertions`. Competing hypotheses (`data.hypotheses` / `data.hypothesis_evidence`), saved OQL views (`data.saved_views`), per-case ontology schemas (`data.ontology_schema`), and passive watchlists (`data.watch_rules` / `data.alerts`) are Format-5 additive (`#[serde(default)]`) and do not bump the archive version. `proposals.decided_by`, `resolutions`, `events`, `audit`, `members`, `property_assertions`, `hypotheses`, `hypothesis_evidence`, `saved_views`, `ontology_schema`, `watch_rules`, `alerts`, and `marking` are optional (`#[serde(default)]`); version-1–4 archives still import (≤4 synthesizes assertions from `entities.fields`). `--rename` remaps Event, audit, assertion, hypothesis, saved-view, watch-rule, and alert UUIDs and `entity_ids` / `target_ids` / `superseded_by` / evidence links / `matched_entity_ids`. File ingest uses a **separate** envelope (`os-int-evidence-batch`, `format_version` 1) and does not bump the archive version. Optional batch `events` is additive. Playbook YAML uses a third envelope (`os-int-playbook`, `format_version` 1); `playbook_runs` / `automations` stay local like `ui_state` and do not bump the archive version. Timeline kind `playbook_run` is an additive open-enum key. Field list, EvidenceBatch ingest shape, reserved later-version keys, and bump rules: [Ontology Exchange Format](ontology-exchange.md). Connectors: [connectors.md](connectors.md). Object types and link verbs: [Ontology](ontology.md). Playbooks: [playbooks.md](playbooks.md). GeoJSON is a separate export (`os-int export --format geojson` or `os-int geojson`), not this archive.

## See also

- [Ontology Exchange Format](ontology-exchange.md)
- [Playbooks](playbooks.md)
- [Collaboration](collaboration.md)
- [Architecture — storage layout](ARCHITECTURE.md#storage-layout)
- [User guide — where files live](guide.md#where-files-live)
- [Examples — export and import](examples.md#write-a-report-and-hand-the-case-over)
