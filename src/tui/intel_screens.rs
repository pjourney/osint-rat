//! Board renderers for ACH and Graph Intelligence cut views.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::app::{AchBoardRow, App, IntelBoardRow, IntelPane};
use crate::model::{EvidenceKind, EvidenceStance};
use crate::sanitize::sanitize_line;

use super::theme::Theme;
use super::widgets::{ellipsize, empty_state, pane_title, provenance_glyph};

pub fn draw_ach(frame: &mut Frame, area: Rect, app: &App, theme: &Theme, focused: bool) {
    let mut lines = vec![pane_title("ACH MATRIX", focused, theme)];
    let rows = app.ach_board_rows();
    if rows.is_empty() {
        lines.extend(empty_state(
            "No hypotheses yet",
            "Add competing hypotheses, then link evidence with a stance.",
            "palette: ACH matrix · os-int hypothesis add",
            theme,
        ));
        frame.render_widget(Paragraph::new(lines), area);
        return;
    }
    let matrix = app.ensure_ach_matrix();
    if let Some(matrix) = matrix.as_ref() {
        let headers: Vec<String> = matrix
            .hypotheses
            .iter()
            .take(6)
            .map(|row| format!("H{}", row.seq))
            .collect();
        if !headers.is_empty() {
            lines.push(Line::from(Span::styled(
                format!("  {:<28} {}", "evidence \\ hyp", headers.join(" ")),
                theme.muted,
            )));
        }
    }
    let height = area.height.saturating_sub(2) as usize;
    let start = app.selected.saturating_sub(height.saturating_sub(1) / 2);
    for (index, row) in rows.iter().enumerate().skip(start).take(height.max(1)) {
        let selected = index == app.selected;
        let style = if selected { theme.selected } else { theme.fg };
        let cursor = if selected { theme.glyphs.focus } else { " " };
        match row {
            AchBoardRow::Hypothesis { row, .. } => {
                lines.push(Line::from(vec![
                    Span::styled(format!("{cursor}H{} ", row.seq), style),
                    Span::styled(
                        format!(
                            "#{:<2} inconsist={:<3} support={:<3} {}",
                            row.rank,
                            row.inconsistency_score,
                            row.support_score,
                            ellipsize(&row.title, 36, theme.glyphs.ascii)
                        ),
                        style,
                    ),
                    Span::styled(format!("  ({})", row.status.as_str()), theme.muted),
                ]));
            }
            AchBoardRow::Evidence {
                row,
                label,
                provenance,
                admiralty,
                ..
            } => {
                let glyph = provenance
                    .map(|value| provenance_glyph(value, theme))
                    .unwrap_or_else(|| Span::styled(theme.glyphs.dash().to_string(), theme.muted));
                let cells = stance_cells(row, matrix.as_ref(), theme);
                let grade = admiralty
                    .as_deref()
                    .map(|value| format!(" [{value}]"))
                    .unwrap_or_default();
                let mut spans = vec![
                    Span::styled(format!("{cursor}{} ", kind_tag(row.evidence_kind)), style),
                    glyph,
                    Span::styled(
                        format!(" {}{}", ellipsize(label, 24, theme.glyphs.ascii), grade),
                        style,
                    ),
                    Span::raw("  "),
                ];
                spans.extend(cells);
                if row.diagnostic {
                    spans.push(Span::styled("  diag", theme.warn));
                }
                lines.push(Line::from(spans));
            }
        }
    }
    frame.render_widget(Paragraph::new(lines), area);
}

pub fn draw_intel(frame: &mut Frame, area: Rect, app: &App, theme: &Theme, focused: bool) {
    let pane = app.intel.intel.pane;
    let tabs = IntelPane::ALL
        .iter()
        .map(|candidate| {
            let mark = if *candidate == pane { "[" } else { " " };
            let end = if *candidate == pane { "]" } else { " " };
            format!("{mark}{}:{end}{}", candidate.hint(), candidate.label())
        })
        .collect::<Vec<_>>()
        .join("  ");
    let mut lines = vec![
        pane_title(&format!("INTEL · {}", pane.label()), focused, theme),
        Line::from(Span::styled(tabs, theme.muted)),
    ];
    let rows = app.intel_board_rows();
    if rows.is_empty() {
        lines.extend(empty_state(
            "Nothing to show",
            "Open a case with entities or events, then press i.",
            "u centrality  w pattern-of-life  d co-occurrence",
            theme,
        ));
        frame.render_widget(Paragraph::new(lines), area);
        return;
    }
    let height = area.height.saturating_sub(3) as usize;
    let start = app.selected.saturating_sub(height.saturating_sub(1) / 2);
    for (index, row) in rows.iter().enumerate().skip(start).take(height.max(1)) {
        let selected = index == app.selected;
        let style = if selected { theme.selected } else { theme.fg };
        let cursor = if selected { theme.glyphs.focus } else { " " };
        match row {
            IntelBoardRow::Header(text) => {
                lines.push(Line::from(Span::styled(
                    format!(" {}", sanitize_line(text)),
                    theme.header,
                )));
            }
            IntelBoardRow::Metric(text) => {
                lines.push(Line::from(vec![
                    Span::styled(cursor.to_string(), style),
                    Span::styled(sanitize_line(text).into_owned(), style),
                ]));
            }
            IntelBoardRow::Empty(text) => {
                lines.extend(empty_state(
                    "Empty",
                    &sanitize_line(text),
                    "collect · ingest · events",
                    theme,
                ));
            }
            IntelBoardRow::Entity { label, detail, .. } => {
                lines.push(Line::from(vec![
                    Span::styled(cursor.to_string(), style),
                    Span::styled(
                        format!("{:<32}", ellipsize(label, 32, theme.glyphs.ascii)),
                        style,
                    ),
                    Span::styled(
                        format!(" {}", ellipsize(detail, 40, theme.glyphs.ascii)),
                        theme.muted,
                    ),
                ]));
            }
            IntelBoardRow::Lead { label, detail, .. } => {
                lines.push(Line::from(vec![
                    Span::styled(format!("{cursor}ANL "), theme.warn),
                    Span::styled(
                        format!("{:<28}", ellipsize(label, 28, theme.glyphs.ascii)),
                        style,
                    ),
                    Span::styled(
                        format!(" {}", ellipsize(detail, 36, theme.glyphs.ascii)),
                        theme.muted,
                    ),
                ]));
            }
        }
    }
    frame.render_widget(Paragraph::new(lines), area);
}

fn kind_tag(kind: EvidenceKind) -> &'static str {
    match kind {
        EvidenceKind::Source => "SRC",
        EvidenceKind::Finding => "FND",
        EvidenceKind::Entity => "ENT",
        EvidenceKind::Event => "EVT",
        EvidenceKind::Note => "NTE",
    }
}

fn stance_cells(
    row: &crate::model::AchEvidenceRow,
    matrix: Option<&crate::model::AchMatrix>,
    theme: &Theme,
) -> Vec<Span<'static>> {
    let Some(matrix) = matrix else {
        return Vec::new();
    };
    let mut spans = Vec::new();
    for hypothesis in matrix.hypotheses.iter().take(6) {
        let cell = row
            .cells
            .iter()
            .find(|cell| cell.hypothesis_id == hypothesis.hypothesis_id);
        let (glyph, style) = match cell.map(|cell| cell.stance) {
            Some(EvidenceStance::Supports) => ("+", theme.ok),
            Some(EvidenceStance::Refutes) => ("-", theme.err),
            Some(EvidenceStance::Neutral) => ("~", theme.muted),
            None => (".", theme.rule),
        };
        spans.push(Span::styled(format!("{glyph} "), style));
    }
    spans
}
