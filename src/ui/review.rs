use crate::ui::choose::*;
use crate::ui::chrome::*;
use crate::ui::table;
use crate::ui::term::*;
use crate::ui::{LINE_KEYS, SIDE};
use crate::Error;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

pub(crate) fn sheet_of(
    frame: &mut Frame,
    area: Rect,
    lines: &[Line<'static>],
    keys: &str,
    focus: usize,
    tail: usize,
) {
    let keys = hint_row(keys);
    let [body, foot] = Layout::vertical([
        Constraint::Min(1),
        Constraint::Length(u16::from(!keys.is_empty())),
    ])
    .areas(area);
    let (rows, pinned) = lines.split_at(tail.min(lines.len()));
    let inline =
        !rows.is_empty() && CHROME.get().is_none() && OVERLAY.with(std::cell::Cell::get).is_none();
    let legend_gap = usize::from(inline && body.height >= 4);
    let height = usize::from(body.height) - legend_gap;
    let fixed = pinned.len().min(height);
    let room = match inline {
        true => rows.len().min(height - fixed),
        false => height - fixed,
    };
    let [above, below] = Layout::vertical([
        Constraint::Length(to_cells(room)),
        Constraint::Length(to_cells(fixed)),
    ])
    .areas(body);
    let marked = overflows(rows.len(), room);
    let inner = match marked {
        true => room - 2,
        false => room,
    };
    let at = match focus < rows.len() {
        true => focus,
        false => rows.len().saturating_sub(1),
    };
    let scroll = at
        .saturating_sub(inner.saturating_sub(1))
        .min(rows.len().saturating_sub(inner));
    let listed = match marked {
        true => Rect {
            y: above.y + 1,
            height: to_cells(inner),
            ..above
        },
        false => above,
    };
    frame.render_widget(
        Paragraph::new(rows.to_vec()).scroll((to_cells(scroll), 0)),
        listed,
    );
    if marked {
        let hidden = rows.len().saturating_sub(scroll + inner);
        markers(frame, above, "     ", scroll, hidden);
    }
    let first = match focus >= tail {
        true => (focus - tail).saturating_sub(fixed.saturating_sub(1)),
        false => 0,
    };
    frame.render_widget(
        Paragraph::new(pinned[first.min(pinned.len())..].to_vec()),
        below,
    );
    frame.render_widget(Line::from(keys.dim()), foot);
}

pub fn review(
    question: &str,
    rows: &[(String, String)],
    action: &str,
    keys: &str,
    blocked: Option<&str>,
    at: usize,
) -> Result<Option<usize>, Error> {
    let options = sheet(rows, action, blocked);
    let chosen = inline(to_cells(options.len() + 2), |terminal| {
        pick(
            terminal,
            question,
            &options,
            keys,
            at.min(options.len() - 1),
        )
    })?;
    // The row count is the action's returned index, because the action is not a row.
    Ok(chosen.map(|at| at.min(rows.len())))
}

pub(crate) fn decide_content_height(
    heading: &str,
    note: &str,
    warning: &[&str],
    rows: &[(String, String)],
) -> usize {
    let cost = match note.is_empty() {
        true => 0,
        false => table::wrap(note, PANEL_ROOM).len() + 2,
    };
    let warned = match warning.is_empty() {
        true => 0,
        false => warning.len() + 1,
    };
    rows.len() + 3 + cost + warned + usize::from(!head_row(heading).is_empty())
}

pub(crate) const LINE_ROWS: u16 = 3;

pub fn decide(
    heading: &str,
    note: &str,
    warning: &[&str],
    rows: &[(String, String)],
    ready: &str,
    yes: &str,
    no: &str,
) -> Result<bool, Error> {
    let content = decide_content_height(heading, note, warning, rows);
    let mut button = 0;
    inline(to_cells(content + 2), |terminal| loop {
        if !decide_fits(
            content,
            terminal
                .size()
                .map_err(|err| err.to_string())?
                .height
                .into(),
        ) {
            return Err(Error::Failed(
                "the confirmation is too tall to show every destructive change".to_string(),
            ));
        }
        render(terminal, to_cells(content), SIDE, heading, |frame, area| {
            decide_draw(
                frame, area, heading, note, warning, rows, ready, yes, no, button,
            )
        })?;
        let Some(key) = read()? else { continue };
        match key {
            KeyCode::Left | KeyCode::Up | KeyCode::Char('h') | KeyCode::Char('k') => button = 0,
            KeyCode::Right | KeyCode::Down | KeyCode::Char('l') | KeyCode::Char('j') => {
                button = 1;
            }
            KeyCode::Enter => return Ok(button == 0),
            KeyCode::Esc | KeyCode::Char('q') => return Ok(false),
            _ => {}
        }
    })
}

pub(crate) fn decide_fits(content: usize, height: usize) -> bool {
    content.saturating_add(2) <= height
}

#[expect(
    clippy::too_many_arguments,
    reason = "each parameter is distinct state of the confirmation screen"
)]
pub(crate) fn decide_draw(
    frame: &mut Frame,
    area: Rect,
    heading: &str,
    note: &str,
    warning: &[&str],
    rows: &[(String, String)],
    ready: &str,
    yes: &str,
    no: &str,
    button: usize,
) {
    let head = head_row(heading);
    let mut lines: Vec<Line> = Vec::new();
    if !head.is_empty() {
        lines.push(Line::from(Span::styled(
            head.to_string(),
            Style::new().fg(ACCENT).bold(),
        )));
    }
    lines.push(Line::from(Span::styled(
        ready.to_string(),
        Style::new().fg(Color::White).bold(),
    )));
    if !note.is_empty() {
        lines.push(Line::default());
        for line in table::wrap(note, PANEL_ROOM) {
            lines.push(Line::from(Span::styled(line, Style::new())));
        }
        lines.push(Line::default());
    }
    for line in warning {
        lines.push(Line::from(Span::styled(
            (*line).to_string(),
            Style::new().fg(AMBER).bold(),
        )));
    }
    if !warning.is_empty() {
        lines.push(Line::default());
    }
    let width = rows
        .iter()
        .map(|(label, _)| label.chars().count())
        .max()
        .unwrap_or(0);
    for (label, value) in rows {
        lines.push(Line::from(vec![
            Span::styled(format!("{label:<width$}"), Style::new()),
            Span::raw("  "),
            Span::styled(value.clone(), Style::new().dim()),
        ]));
    }
    let mut buttons: Vec<Span<'static>> = vec![Span::raw("  ")];
    for (at, action) in [yes, no].into_iter().enumerate() {
        let style = match at == button {
            true => Style::new().fg(HIGHLIGHT).bold().reversed(),
            false => Style::new(),
        };
        buttons.push(Span::styled(format!("  {action}  "), style));
        buttons.push(Span::raw(" "));
    }
    let footer = vec![Line::default(), Line::from(buttons)];

    let widest = to_cells(
        lines
            .iter()
            .chain(&footer)
            .map(Line::width)
            .max()
            .unwrap_or(0),
    );
    let placed = match boxed() {
        true => {
            let all = to_cells(lines.len() + footer.len());
            centred(area, widest, all)
        }
        false => area,
    };
    let [body, act] = Layout::vertical([
        Constraint::Min(0),
        Constraint::Length(to_cells(footer.len())),
    ])
    .areas(placed);
    frame.render_widget(Paragraph::new(lines), body);
    frame.render_widget(Paragraph::new(footer), act);
}

pub fn offer_over(
    question: &str,
    rows: Vec<Choice>,
    actions: &[Choice],
    keys: &str,
) -> Result<Option<usize>, Error> {
    let mut options = rows;
    let first = options.len() + 1;
    options.push(Choice::new("", ""));
    options.extend(actions.iter().cloned());
    let chosen = inline(to_cells(options.len() + 2), |terminal| {
        pick(terminal, question, &options, keys, first)
    })?;
    Ok(chosen.and_then(|chosen| chosen.checked_sub(first)))
}

fn sheet(rows: &[(String, String)], action: &str, blocked: Option<&str>) -> Vec<Choice> {
    let width = rows
        .iter()
        .map(|(label, _)| label.chars().count())
        .max()
        .unwrap_or(0);
    let mut options: Vec<Choice> = rows
        .iter()
        .map(|(label, value)| Choice::new(format!("{label:<width$}"), value))
        .collect();
    options.push(Choice::new("", ""));
    options.push(match blocked {
        None => Choice::new(action, ""),
        Some(why) => Choice::new(action, why).unavailable(),
    });
    options
}

pub fn line(question: &str, prefix: &str, default: Option<&str>) -> Result<Option<String>, Error> {
    line_with_placeholder(question, prefix, None, default)
}

pub fn line_with_placeholder(
    question: &str,
    prefix: &str,
    placeholder: Option<&str>,
    default: Option<&str>,
) -> Result<Option<String>, Error> {
    inline(LINE_ROWS, |terminal| {
        let mut typed = String::new();
        let mut finished: Option<Option<String>> = None;
        loop {
            render(terminal, LINE_ROWS, LINE_KEYS, question, |frame, area| {
                written(frame, area, question, prefix, &typed, default, placeholder)
            })?;
            if let Some(done) = finished.take() {
                return Ok(done);
            }
            let Some(key) = read()? else { continue };
            match key {
                KeyCode::Enter => {
                    freeze(Kept::Answered);
                    finished = Some(Some(typed.clone()));
                }
                KeyCode::Esc => {
                    freeze(Kept::Cancelled);
                    finished = Some(None);
                }
                KeyCode::Backspace => {
                    typed.pop();
                }
                KeyCode::Char(letter) => typed.push(letter),
                _ => {}
            }
        }
    })
}

pub fn line_or_empty(question: &str, prefix: &str, default: Option<&str>) -> Result<String, Error> {
    Ok(line(question, prefix, default)?.unwrap_or_default())
}

pub(crate) fn written(
    frame: &mut Frame,
    area: Rect,
    question: &str,
    prefix: &str,
    typed: &str,
    default: Option<&str>,
    placeholder: Option<&str>,
) {
    let heading = head_row(question);
    let [head, body, foot] = Layout::vertical([
        Constraint::Length(u16::from(!heading.is_empty())),
        Constraint::Min(1),
        Constraint::Length(1),
    ])
    .areas(area);
    let mut said = vec![Span::styled(
        heading.to_string(),
        Style::new().fg(ACCENT).bold(),
    )];
    if answered() {
        let taken = match (typed.is_empty(), default) {
            (true, Some(default)) => default,
            _ => typed,
        };
        said.push(Span::styled(
            format!("  {prefix}{taken}"),
            Style::new().fg(KEPT_ANSWER),
        ));
        frame.render_widget(Line::from(said), head);
        return;
    }
    if !heading.is_empty() {
        frame.render_widget(Line::from(said), head);
    }
    let answer = match (typed.is_empty(), placeholder, default) {
        (true, Some(placeholder), _) => Span::styled(placeholder, Style::new().dim()),
        (true, None, Some(default)) => Span::styled(default, Style::new().dim()),
        _ => Span::raw(typed),
    };
    frame.render_widget(Line::from(vec![Span::raw(prefix), answer]), body);
    frame.render_widget(Line::from(hint_row(LINE_KEYS).dim()), foot);
}
