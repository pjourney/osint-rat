//! TestBackend render and key-handling coverage for analytical cut views.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::TestBackend;

use crate::app::{Action, App, IntelPane, OqlFocus, Overlay, View};
use crate::config::Config;
use crate::model::{
    EntityKind, EvidenceKind, EvidenceStance, EvidenceWeight, Marking, NewSource, Provenance,
    SourceKind,
};
use crate::paths::AppPaths;
use crate::storage::{LinkHypothesisEvidence, NewPage as StorageNewPage, NewSourceRecord, Store};
use crate::tui::draw;
use crate::tui::keymap::map_key;

fn test_app() -> (tempfile::TempDir, App) {
    let directory = tempfile::tempdir().expect("tempdir");
    let paths = AppPaths::new(
        directory.path().join("config.toml"),
        directory.path().join("data"),
    );
    paths.ensure_dirs().expect("dirs");
    let store = Store::open(&paths.database()).expect("store");
    let app = App::new(Config::default(), paths, store);
    (directory, app)
}

fn create_case(app: &mut App, name: &str) {
    app.dispatch(Action::Command("new_investigation"))
        .expect("form");
    if let Overlay::Form(form) = &mut app.overlay {
        form.fields[0].value.set(name);
    }
    app.dispatch(Action::Submit).expect("create");
}

fn visible_text(terminal: &Terminal<TestBackend>) -> String {
    terminal
        .backend()
        .buffer()
        .content()
        .iter()
        .map(|cell| cell.symbol())
        .collect()
}

fn draw_size(app: &App, width: u16, height: u16) -> String {
    let backend = TestBackend::new(width, height);
    let mut terminal = Terminal::new(backend).expect("terminal");
    terminal.draw(|frame| draw(frame, app)).expect("draw");
    visible_text(&terminal)
}

fn press(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn seed_graph_case(app: &mut App) -> uuid::Uuid {
    create_case(app, "Intel Fixture");
    let investigation_id = app.workspace.as_ref().expect("workspace").id();
    let page = app
        .store
        .create_page(StorageNewPage::new(
            investigation_id,
            "",
            crate::model::PageKind::Domain,
            Some("example.com"),
        ))
        .expect("page");
    let mut batch = crate::model::EvidenceBatch::new();
    let source =
        crate::model::NewSource::collected(SourceKind::Dns, "dns", "DNS records for example.com");
    let key = batch.add_source(source);
    let domain = crate::model::EntityKey::new(EntityKind::Domain, "example.com");
    let ip = crate::model::EntityKey::new(EntityKind::Ip, "192.0.2.10");
    let host = crate::model::EntityKey::new(EntityKind::Hostname, "www.example.com");
    batch.relate(&domain, "resolves_to", &ip, Some(key));
    batch.relate(&domain, "has_hostname", &host, Some(key));
    app.store
        .apply_batch(
            crate::storage::ApplyContext {
                investigation_id,
                page_id: Some(page.id),
                job_id: None,
            },
            &batch,
        )
        .expect("apply");
    app.open_investigation(investigation_id).expect("reload");
    investigation_id
}

fn seed_ach(app: &mut App, investigation_id: uuid::Uuid) {
    let h1 = app
        .store
        .add_hypothesis(
            investigation_id,
            "Compromised registrar",
            "Attacker controls the registrar account.",
            Marking::Unmarked,
            Provenance::Analyst,
        )
        .expect("h1");
    let h2 = app
        .store
        .add_hypothesis(
            investigation_id,
            "Lookalike domain",
            "Typosquat unrelated to the victim.",
            Marking::Unmarked,
            Provenance::Analyst,
        )
        .expect("h2");
    let source = app
        .store
        .add_source(NewSourceRecord {
            investigation_id,
            page_id: None,
            job_id: None,
            source: NewSource::collected(SourceKind::Dns, "dns", "WHOIS mismatch"),
        })
        .expect("source");
    app.store
        .link_hypothesis_evidence(
            investigation_id,
            LinkHypothesisEvidence {
                hypothesis_id: h1.id,
                evidence_kind: EvidenceKind::Source,
                evidence_id: source.id,
                stance: EvidenceStance::Supports,
                weight: EvidenceWeight::High,
                rationale: "WHOIS email changed".into(),
                provenance: Provenance::Analyst,
            },
        )
        .expect("link support");
    app.store
        .link_hypothesis_evidence(
            investigation_id,
            LinkHypothesisEvidence {
                hypothesis_id: h2.id,
                evidence_kind: EvidenceKind::Source,
                evidence_id: source.id,
                stance: EvidenceStance::Refutes,
                weight: EvidenceWeight::Medium,
                rationale: "Different registrant pattern".into(),
                provenance: Provenance::Analyst,
            },
        )
        .expect("link refute");
    app.open_investigation(investigation_id).expect("reload");
}

#[test]
fn empty_ach_intel_oql_pivot_render_without_panic() {
    let (_directory, mut app) = test_app();
    create_case(&mut app, "Empty Intel");
    app.dispatch(Action::Command("ach_matrix")).expect("ach");
    assert_eq!(app.view, View::Ach);
    let text = draw_size(&app, 80, 24);
    assert!(
        text.contains("No hypotheses") || text.contains("ACH"),
        "{text}"
    );
    let tiny = draw_size(&app, 40, 12);
    assert!(!tiny.is_empty());

    app.dispatch(Action::Command("open_intel")).expect("intel");
    assert_eq!(app.view, View::Intel);
    let text = draw_size(&app, 80, 24);
    assert!(
        text.contains("INTEL") || text.contains("Centrality") || text.contains("Empty"),
        "{text}"
    );
    let _ = draw_size(&app, 40, 12);

    app.dispatch(Action::Command("open_oql")).expect("oql");
    assert!(matches!(app.overlay, Overlay::Oql));
    let text = draw_size(&app, 80, 24);
    assert!(text.contains("OQL"), "{text}");
    app.dispatch(Action::Cancel).expect("close oql");

    app.dispatch(Action::Command("open_pivot")).expect("pivot");
    assert!(matches!(app.overlay, Overlay::Pivot));
    let text = draw_size(&app, 80, 24);
    assert!(
        text.contains("Pivot") || text.contains("pivot") || text.contains("overlap"),
        "{text}"
    );
    let _ = draw_size(&app, 40, 12);
}

#[test]
fn populated_ach_and_intel_render() {
    let (_directory, mut app) = test_app();
    let investigation_id = seed_graph_case(&mut app);
    seed_ach(&mut app, investigation_id);

    app.dispatch(Action::Command("ach_matrix")).expect("ach");
    let text = draw_size(&app, 120, 36);
    assert!(text.contains("ACH") || text.contains("inconsist"), "{text}");
    assert!(
        text.contains("Compromised") || text.contains("Lookalike") || text.contains("H1"),
        "{text}"
    );

    app.dispatch(Action::Command("open_intel")).expect("intel");
    let text = draw_size(&app, 120, 36);
    assert!(
        text.contains("INTEL") || text.contains("PageRank") || text.contains("Centrality"),
        "{text}"
    );
    app.dispatch(Action::Command("intel_pattern")).expect("pol");
    assert_eq!(app.intel.intel.pane, IntelPane::PatternOfLife);
    let text = draw_size(&app, 120, 36);
    assert!(
        text.contains("Pattern")
            || text.contains("cadence")
            || text.contains("entropy")
            || text.contains("activity"),
        "{text}"
    );
    app.dispatch(Action::Command("intel_cooccur")).expect("co");
    assert_eq!(app.intel.intel.pane, IntelPane::CoOccurrence);
    let text = draw_size(&app, 120, 36);
    assert!(
        text.contains("Co-Occurrence") || text.contains("ANL") || text.contains("co-occurrence"),
        "{text}"
    );
}

#[test]
fn oql_valid_and_malformed_inline_errors() {
    let (_directory, mut app) = test_app();
    let investigation_id = seed_graph_case(&mut app);
    app.store
        .save_view(investigation_id, "DOMAINS", "", "kind = domain", None)
        .expect("saved");
    app.open_investigation(investigation_id).expect("reload");

    app.dispatch(Action::Command("open_oql")).expect("oql");
    app.intel.oql.query.set("kind = domain");
    app.intel.oql.focus = OqlFocus::Query;
    app.dispatch(Action::Select).expect("run");
    assert!(app.intel.oql.error.is_none(), "{:?}", app.intel.oql.error);
    assert!(!app.intel.oql.matches.is_empty(), "expected domain matches");
    let text = draw_size(&app, 80, 24);
    assert!(text.contains("match") || text.contains("domain"), "{text}");

    app.intel.oql.query.set("kind === not-oql");
    app.intel.oql.focus = OqlFocus::Query;
    app.dispatch(Action::Select).expect("run bad");
    assert!(app.intel.oql.error.is_some(), "expected inline error");
    assert!(matches!(app.overlay, Overlay::Oql));
    let text = draw_size(&app, 80, 24);
    assert!(text.contains("error") || text.contains("OQL"), "{text}");
}

#[test]
fn intel_keys_and_small_terminals() {
    let overlay = Overlay::None;
    assert!(matches!(
        map_key(
            press(KeyCode::Char('i')),
            &overlay,
            View::Entities,
            false,
            false,
            false
        ),
        Some(Action::Command("open_intel"))
    ));
    assert!(matches!(
        map_key(
            press(KeyCode::Char('o')),
            &overlay,
            View::Overview,
            false,
            false,
            false
        ),
        Some(Action::Command("open_oql"))
    ));
    assert!(matches!(
        map_key(
            press(KeyCode::Char('v')),
            &overlay,
            View::Overview,
            false,
            false,
            false
        ),
        Some(Action::Command("ach_matrix"))
    ));
    assert!(matches!(
        map_key(
            press(KeyCode::Char('u')),
            &overlay,
            View::Intel,
            false,
            false,
            false
        ),
        Some(Action::Command("intel_centrality"))
    ));

    let (_directory, mut app) = test_app();
    create_case(&mut app, "Tiny");
    for view_cmd in ["ach_matrix", "open_intel"] {
        app.dispatch(Action::Command(view_cmd)).expect(view_cmd);
        for (w, h) in [(80u16, 24u16), (40u16, 12u16)] {
            let text = draw_size(&app, w, h);
            assert!(!text.is_empty(), "{view_cmd} {w}x{h}");
        }
    }
}

#[test]
fn pivot_respects_marking_ceiling() {
    let (_directory, mut app) = test_app();
    create_case(&mut app, "Pivot Low");
    let low_id = app.workspace.as_ref().expect("ws").id();
    let page = app
        .store
        .create_page(StorageNewPage::new(
            low_id,
            "",
            crate::model::PageKind::Domain,
            Some("shared.example"),
        ))
        .expect("page");
    let mut batch = crate::model::EvidenceBatch::new();
    let source = NewSource::collected(SourceKind::Dns, "dns", "shared");
    let key = batch.add_source(source);
    let domain = crate::model::EntityKey::new(EntityKind::Domain, "shared.example");
    batch.entity(EntityKind::Domain, "shared.example", Some(key));
    let _ = domain;
    app.store
        .apply_batch(
            crate::storage::ApplyContext {
                investigation_id: low_id,
                page_id: Some(page.id),
                job_id: None,
            },
            &batch,
        )
        .expect("apply low");
    app.store
        .set_marking(low_id, Marking::TlpGreen)
        .expect("mark green");

    let high = app
        .store
        .create_investigation("Pivot High", "")
        .expect("high");
    app.store
        .set_marking(high.id, Marking::TlpRed)
        .expect("mark red");
    let high_page = app
        .store
        .create_page(StorageNewPage::new(
            high.id,
            "",
            crate::model::PageKind::Domain,
            Some("shared.example"),
        ))
        .expect("high page");
    let mut batch = crate::model::EvidenceBatch::new();
    let source = NewSource::collected(SourceKind::Dns, "dns", "shared red");
    let key = batch.add_source(source);
    batch.entity(EntityKind::Domain, "shared.example", Some(key));
    app.store
        .apply_batch(
            crate::storage::ApplyContext {
                investigation_id: high.id,
                page_id: Some(high_page.id),
                job_id: None,
            },
            &batch,
        )
        .expect("apply high");

    app.open_investigation(low_id).expect("open low");
    // Select the shared entity.
    app.dispatch(Action::OpenEntities).expect("entities");
    app.pane = crate::app::Pane::Main;
    if let Some(entity) = app.listed_entities().first() {
        app.entity_id = Some(entity.id);
    }
    app.dispatch(Action::Command("open_pivot")).expect("pivot");
    assert!(matches!(app.overlay, Overlay::Pivot));
    let text = draw_size(&app, 100, 30);
    assert!(
        !text.to_ascii_lowercase().contains("pivot high"),
        "above-ceiling case must not leak\n{text}"
    );
    let lines = app.pivot_panel_lines().join("\n");
    assert!(
        !lines.to_ascii_lowercase().contains("pivot high"),
        "above-ceiling case must not leak in panel lines\n{lines}"
    );
}

#[test]
fn analytical_cache_keyed_by_revision() {
    let (_directory, mut app) = test_app();
    let investigation_id = seed_graph_case(&mut app);
    app.dispatch(Action::Command("open_intel")).expect("intel");
    let first = app.ensure_centrality().expect("centrality");
    let again = app.ensure_centrality().expect("cached");
    assert_eq!(first.entity_count, again.entity_count);
    // Touch workspace revision and ensure cache rebuilds without panic.
    app.store
        .add_hypothesis(
            investigation_id,
            "Cache bust",
            "",
            Marking::Unmarked,
            Provenance::Analyst,
        )
        .expect("hyp");
    app.open_investigation(investigation_id).expect("reload");
    app.dispatch(Action::Command("open_intel")).expect("intel2");
    let _ = app.ensure_centrality();
    let _ = draw_size(&app, 80, 24);
}
