//! Modal overlays: help, command palette, search, forms, agent prompt, doctor.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph, Wrap};

use crate::app::commands::filtered;
use crate::app::{App, OqlFocus, Overlay};
use crate::doctor::CheckStatus;
use crate::sanitize::sanitize_line;

use super::keymap::help_text_for;
use super::theme::Theme;
use super::widgets::{centered, ellipsize, empty_state, input_line, list_from, pane_block};

pub fn draw(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    match &app.overlay {
        Overlay::None => {}
        Overlay::Help => text_modal(
            frame,
            area,
            "Help",
            &help_text_for(theme.glyphs.ascii),
            app.scroll,
            theme,
        ),
        Overlay::Doctor => doctor(frame, area, app, theme),
        Overlay::Text {
            title,
            body,
            scroll,
        } => text_modal(frame, area, title, body, *scroll, theme),
        Overlay::Palette { query, selected } => palette(frame, area, query, *selected, theme),
        Overlay::Search { query, selected } => search(frame, area, app, query, *selected, theme),
        Overlay::AgentPrompt { input } => agent_prompt(frame, area, app, input, theme),
        Overlay::Form(form) => form_modal(frame, area, form, theme),
        Overlay::Confirm { title, message, .. } => confirm(frame, area, title, message, theme),
        Overlay::TableFilter { .. } => {}
        Overlay::ThemeCycle { original, index } => {
            theme_cycle(frame, area, original, *index, theme)
        }
        Overlay::Oql => oql_bar(frame, area, app, theme),
        Overlay::Pivot => pivot_panel(frame, area, app, theme),
    }
}

fn text_modal(frame: &mut Frame, area: Rect, title: &str, body: &str, scroll: u16, theme: &Theme) {
    let popup = centered(area, 72, 22);
    frame.render_widget(Clear, popup);
    frame.render_widget(
        Paragraph::new(body)
            .wrap(Wrap { trim: false })
            .scroll((scroll, 0))
            .block(pane_block(title, true, theme)),
        popup,
    );
}

fn doctor(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let mut lines = vec![
        Line::from("Environment checks used by bug reports."),
        Line::from(""),
    ];
    for check in app.doctor_checks() {
        let style = match check.status {
            CheckStatus::Ok => theme.ok,
            CheckStatus::Missing => theme.muted,
            CheckStatus::Warn => theme.warn,
        };
        lines.push(Line::from(vec![
            Span::raw(format!("{:<14} ", check.name)),
            Span::styled(format!("{:<8}", check.status.symbol()), style),
            Span::raw(ellipsize(&check.detail, 48, theme.glyphs.ascii)),
        ]));
    }
    let popup = centered(area, 72, 20);
    frame.render_widget(Clear, popup);
    frame.render_widget(
        Paragraph::new(lines).block(pane_block("Doctor", true, theme)),
        popup,
    );
}

fn palette(
    frame: &mut Frame,
    area: Rect,
    query: &crate::app::Input,
    selected: usize,
    theme: &Theme,
) {
    let commands = filtered(&query.value);
    let items: Vec<String> = commands
        .iter()
        .map(|command| format!("{:<22}  {}", command.title, command.hint))
        .collect();
    let height = overlay_height(items.len(), 4, 8, 18);
    let popup = centered(area, 56, height);
    frame.render_widget(Clear, popup);
    let rows = ratatui::layout::Layout::vertical([
        ratatui::layout::Constraint::Length(3),
        ratatui::layout::Constraint::Min(3),
    ])
    .split(popup);
    frame.render_widget(
        Paragraph::new(input_line(query)).block(pane_block("Command palette", true, theme)),
        rows[0],
    );
    frame.render_widget(
        list_from(items, selected, theme).block(pane_block("Commands", false, theme)),
        rows[1],
    );
}

fn search(
    frame: &mut Frame,
    area: Rect,
    app: &App,
    query: &crate::app::Input,
    selected: usize,
    theme: &Theme,
) {
    let hits = app.search_hits(&query.value);
    let items: Vec<String> = hits
        .iter()
        .map(|hit| format!("{:<8}  {}", hit.kind, hit.label))
        .collect();
    let height = overlay_height(items.len(), 4, 8, 20);
    let popup = centered(area, 64, height);
    frame.render_widget(Clear, popup);
    let rows = ratatui::layout::Layout::vertical([
        ratatui::layout::Constraint::Length(3),
        ratatui::layout::Constraint::Min(3),
    ])
    .split(popup);
    frame.render_widget(
        Paragraph::new(input_line(query)).block(pane_block("Search investigation", true, theme)),
        rows[0],
    );
    if items.is_empty() {
        frame.render_widget(
            Paragraph::new(empty_state(
                "No matches",
                "Type to search pages, entities, findings, and sources.",
                &["Enter opens a hit", "Esc closes"].join(theme.glyphs.sep()),
                theme,
            ))
            .block(pane_block("Results", false, theme)),
            rows[1],
        );
        return;
    }
    frame.render_widget(
        list_from(items, selected, theme).block(pane_block("Results", false, theme)),
        rows[1],
    );
}

fn agent_prompt(
    frame: &mut Frame,
    area: Rect,
    app: &App,
    input: &crate::app::Input,
    theme: &Theme,
) {
    let popup = centered(area, 70, 8);
    frame.render_widget(Clear, popup);
    let focus = app
        .workspace
        .as_ref()
        .map(|_| {
            format!(
                "Agent: {}   page context included   Ctrl+S to send, Esc to cancel",
                app.agent.profile.name
            )
        })
        .unwrap_or_else(|| "Ask the agent".into());
    let lines = vec![
        Line::from(Span::styled(focus, theme.muted)),
        Line::from(""),
        input_line(input),
    ];
    frame.render_widget(
        Paragraph::new(lines).block(pane_block("Ask agent", true, theme)),
        popup,
    );
}

fn form_modal(frame: &mut Frame, area: Rect, form: &crate::app::FormState, theme: &Theme) {
    let height = overlay_height(form.fields.len().saturating_mul(3), 4, 8, 20);
    let popup = centered(area, 64, height);
    frame.render_widget(Clear, popup);
    let mut lines = Vec::new();
    for (index, field) in form.fields.iter().enumerate() {
        let style = if index == form.index {
            theme.header
        } else {
            Style::default()
        };
        lines.push(Line::from(Span::styled(
            format!("{}  ({})", field.label, field.hint),
            style,
        )));
        if index == form.index {
            lines.push(input_line(&field.value));
        } else {
            lines.push(Line::from(sanitize_line(&field.value.value).into_owned()));
        }
        lines.push(Line::from(""));
    }
    lines.push(Line::from(Span::styled(
        "Ctrl+S submit   Esc cancel   Tab next field",
        theme.muted,
    )));
    let title = match form.kind {
        crate::app::FormKind::NewInvestigation => "New investigation",
        crate::app::FormKind::OpenInvestigation => "Open investigation",
        crate::app::FormKind::NewPage => "New page",
        crate::app::FormKind::NewFinding => "New finding",
        crate::app::FormKind::NewNote => "Note",
        crate::app::FormKind::SettingsAgent => "Agent settings",
        crate::app::FormKind::Ingest => "Ingest file",
        crate::app::FormKind::Playbook => "Run playbook",
        crate::app::FormKind::PlaybookPrompt => "Playbook prompt",
        crate::app::FormKind::Watch => "Watch playbook",
        crate::app::FormKind::Marking => "Set marking",
        crate::app::FormKind::TeamMember => "Add team member",
        crate::app::FormKind::GraphPath => "Shortest path",
        crate::app::FormKind::GraphCommon => "Common neighbors",
    };
    frame.render_widget(
        Paragraph::new(lines).block(pane_block(title, true, theme)),
        popup,
    );
}

fn theme_cycle(frame: &mut Frame, area: Rect, original: &str, index: usize, theme: &Theme) {
    const NAMES: [&str; 5] = ["dark", "light", "mono", "phosphor", "amber"];
    let popup = centered(area, 48, 12);
    frame.render_widget(Clear, popup);
    let mut lines = vec![
        Line::from(Span::styled(
            format!(
                "Palette :theme {} live preview. y saves, Esc reverts.",
                theme.glyphs.dash()
            ),
            theme.muted,
        )),
        Line::from(""),
    ];
    for (i, name) in NAMES.iter().enumerate() {
        let cursor = if i == index % NAMES.len() {
            theme.glyphs.focus
        } else {
            " "
        };
        let mark = if *name == original { " (current)" } else { "" };
        let style = if i == index % NAMES.len() {
            theme.selected
        } else {
            theme.fg
        };
        lines.push(Line::from(Span::styled(
            format!("{cursor} {name}{mark}"),
            style,
        )));
    }
    frame.render_widget(
        Paragraph::new(lines).block(pane_block("Theme", true, theme)),
        popup,
    );
}

/// Popup height from a list length. `as u16` wrapping made 65_533-item lists 1 row tall.
fn overlay_height(items: usize, extra: u16, min: u16, max: u16) -> u16 {
    u16::try_from(items)
        .unwrap_or(u16::MAX)
        .saturating_add(extra)
        .clamp(min, max)
}

fn oql_bar(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let popup = centered(area, 72, 20);
    frame.render_widget(Clear, popup);
    let rows = ratatui::layout::Layout::vertical([
        ratatui::layout::Constraint::Length(3),
        ratatui::layout::Constraint::Length(2),
        ratatui::layout::Constraint::Min(4),
        ratatui::layout::Constraint::Length(6),
    ])
    .split(popup);
    let query_focused = app.intel.oql.focus == OqlFocus::Query;
    frame.render_widget(
        Paragraph::new(input_line(&app.intel.oql.query)).block(pane_block(
            if query_focused {
                "OQL query (Enter runs)"
            } else {
                "OQL query"
            },
            query_focused,
            theme,
        )),
        rows[0],
    );
    let status = if let Some(error) = &app.intel.oql.error {
        Line::from(Span::styled(
            format!("error: {}", sanitize_line(error)),
            theme.err,
        ))
    } else {
        Line::from(Span::styled(
            format!(
                "{} match(es) · Tab focus · Esc close · saved views below",
                app.intel.oql.matches.len()
            ),
            theme.muted,
        ))
    };
    frame.render_widget(Paragraph::new(status), rows[1]);
    let results_focused = app.intel.oql.focus == OqlFocus::Results;
    let items: Vec<String> = if app.intel.oql.matches.is_empty() {
        vec!["(no matches)".into()]
    } else {
        app.intel
            .oql
            .matches
            .iter()
            .map(|hit| {
                format!(
                    "{:<10} {:<24} deg={}",
                    hit.kind,
                    ellipsize(&hit.label, 24, theme.glyphs.ascii),
                    hit.degree
                )
            })
            .collect()
    };
    frame.render_widget(
        list_from(items, app.intel.oql.selected, theme).block(pane_block(
            if results_focused {
                "Matches (Enter → Graph)"
            } else {
                "Matches"
            },
            results_focused,
            theme,
        )),
        rows[2],
    );
    let saved_focused = app.intel.oql.focus == OqlFocus::Saved;
    let saved_items: Vec<String> = if app.intel.oql.saved.is_empty() {
        vec!["(no saved views — bastion view save …)".into()]
    } else {
        app.intel
            .oql
            .saved
            .iter()
            .map(|view| {
                format!(
                    "{:<16} {}",
                    view.name,
                    ellipsize(&view.query, 40, theme.glyphs.ascii)
                )
            })
            .collect()
    };
    frame.render_widget(
        list_from(saved_items, app.intel.oql.saved_selected, theme).block(pane_block(
            if saved_focused {
                "Saved views (Enter loads)"
            } else {
                "Saved views"
            },
            saved_focused,
            theme,
        )),
        rows[3],
    );
}

fn pivot_panel(frame: &mut Frame, area: Rect, app: &App, theme: &Theme) {
    let popup = centered(area, 72, 18);
    frame.render_widget(Clear, popup);
    let mut lines = vec![
        Line::from(Span::styled(
            "Cross-case pivot (read-only · marking ceiling applied)",
            theme.muted,
        )),
        Line::from(""),
    ];
    let body = app.pivot_panel_lines();
    if body.is_empty() {
        lines.extend(empty_state(
            "No overlaps",
            "Select an entity, or open a case with shared identifiers.",
            "p pivot · marking ceiling hides above-ceiling cases",
            theme,
        ));
    } else {
        let scroll = app.intel.pivot.scroll as usize;
        for (index, line) in body.iter().enumerate().skip(scroll).take(12) {
            let style = if index == app.intel.pivot.selected {
                theme.selected
            } else {
                theme.fg
            };
            lines.push(Line::from(Span::styled(
                sanitize_line(line).into_owned(),
                style,
            )));
        }
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Esc close · j/k scroll · Enter never writes",
        theme.muted,
    )));
    frame.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .block(pane_block("Pivot", true, theme)),
        popup,
    );
}

fn confirm(frame: &mut Frame, area: Rect, title: &str, message: &str, theme: &Theme) {
    let popup = centered(area, 56, 8);
    frame.render_widget(Clear, popup);
    let lines = vec![
        Line::from(message.to_string()),
        Line::from(""),
        Line::from(Span::styled("y confirm   Esc cancel", theme.muted)),
    ];
    frame.render_widget(
        Paragraph::new(lines).block(pane_block(title, true, theme)),
        popup,
    );
}

#[cfg(test)]
mod tests {
    use super::overlay_height;

    #[test]
    fn overlay_height_does_not_wrap_on_huge_lists() {
        assert_eq!(overlay_height(0, 4, 8, 18), 8);
        assert_eq!(overlay_height(10, 4, 8, 18), 14);
        assert_eq!(overlay_height(100, 4, 8, 18), 18);
        let wrapping_cast = 65_533usize as u16;
        assert_eq!(wrapping_cast.wrapping_add(4), 1);
        assert_eq!(overlay_height(65_533, 4, 8, 20), 20);
        assert_eq!(overlay_height(usize::MAX, 4, 8, 20), 20);
    }
}
