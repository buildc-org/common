use crate::ui::chrome::*;
use crate::ui::nest::*;
use crate::ui::progress::*;
use crate::ui::term::*;
use crate::ui::{EITHER, EITHER_CANCEL, PICK, TOGGLE, TOGGLE_HIDE, TOGGLE_SHOW};
use crate::Error;
use ratatui::backend::Backend;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{HighlightSpacing, List, ListItem, ListState, Paragraph};
use ratatui::Frame;

#[derive(Clone)]
pub struct Choice {
    pub label: String,
    pub detail: String,
    pub parent: Option<usize>,
    pub group: String,
    pub available: bool,
    pub hidden: bool,
    pub reveal: Option<String>,
    pub dim: bool,
    pub tint: bool,
    pub heading: bool,
    pub warning: bool,
}

impl Choice {
    pub fn new(label: impl Into<String>, detail: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            detail: detail.into(),
            parent: None,
            group: String::new(),
            available: true,
            hidden: false,
            reveal: None,
            dim: false,
            tint: false,
            heading: false,
            warning: false,
        }
    }

    pub fn unavailable(mut self) -> Self {
        self.available = false;
        self.dim = true;
        self
    }

    pub fn hidden(mut self) -> Self {
        self.hidden = true;
        self
    }

    /// The first hidden choice of a list names the key that reveals every hidden choice.
    pub fn hidden_as(mut self, reveal: impl Into<String>) -> Self {
        self.hidden = true;
        self.reveal = Some(reveal.into());
        self
    }

    pub fn content(mut self) -> Self {
        self.available = false;
        self
    }

    pub fn tinted(mut self) -> Self {
        self.tint = true;
        self
    }

    pub fn heading(mut self) -> Self {
        self.available = false;
        self.heading = true;
        self
    }

    pub fn warning(mut self) -> Self {
        self.warning = true;
        self
    }

    pub fn under(mut self, parent: usize) -> Self {
        self.parent = Some(parent);
        self
    }

    pub fn within(mut self, group: impl Into<String>) -> Self {
        self.group = group.into();
        self
    }
}

pub enum Answer {
    Cancelled,
    Chosen(Vec<usize>),
}

pub(crate) const VISIBLE: usize = 8;

pub fn select(question: &str, options: &[Choice]) -> Result<Option<usize>, Error> {
    select_current(question, options, 0)
}

pub fn select_current(
    question: &str,
    options: &[Choice],
    at: usize,
) -> Result<Option<usize>, Error> {
    let mut at = at;
    loop {
        let view = height(options.len());
        let clamped = usize::from(view) < options.len() + FRAME_ROWS;
        let opened_at = rows();
        match inline(view, |terminal| {
            pick_in(
                terminal,
                question,
                options,
                PICK,
                at,
                clamped.then_some(opened_at),
            )
        })? {
            Picked::Chosen(chosen) => return Ok(chosen),
            Picked::Reopen(held) => at = held,
        }
    }
}

pub(crate) enum Picked {
    Chosen(Option<usize>),
    Reopen(usize),
}

pub const WINDOW_WIDTH: u16 = 68;

pub fn choose(
    title: &str,
    keys: &str,
    options: &[&str],
    at: usize,
) -> Result<Option<usize>, Error> {
    let height = to_cells(options.len() + 4);
    in_titled_overlay(WINDOW_WIDTH, height, title, || {
        inline(height, |terminal| {
            let mut cursor = at.min(options.len().saturating_sub(1));
            loop {
                render(terminal, height, keys, "", |frame, area| {
                    let lines: Vec<Line> = options
                        .iter()
                        .enumerate()
                        .map(|(n, option)| {
                            let (marker, style) = match n == cursor {
                                true => ("> ", Style::new().fg(HIGHLIGHT).bold()),
                                false => ("  ", Style::new()),
                            };
                            Line::from(vec![
                                Span::raw(marker),
                                Span::styled((*option).to_string(), style),
                            ])
                        })
                        .collect();
                    frame.render_widget(Paragraph::new(lines), area);
                })?;
                let Some(key) = read()? else { continue };
                match key {
                    KeyCode::Enter => return Ok(options.get(cursor).map(|_| cursor)),
                    KeyCode::Esc | KeyCode::Char('q') => return Ok(None),
                    KeyCode::Up | KeyCode::Char('k') => cursor = cursor.saturating_sub(1),
                    KeyCode::Down | KeyCode::Char('j') => {
                        cursor = (cursor + 1).min(options.len().saturating_sub(1))
                    }
                    _ => {}
                }
            }
        })
    })
}

pub fn confirm_over(
    title: &str,
    heading: &str,
    rows: &[(String, String)],
    yes: &str,
    no: &str,
    keys: &str,
) -> Result<bool, Error> {
    let mut button = 0usize;
    let head = usize::from(!heading.is_empty()) * 2;
    let height = to_cells(rows.len() + head + 2 + 4);
    in_titled_overlay(WINDOW_WIDTH, height, title, || {
        inline(height, |terminal| loop {
            let mut lines: Vec<Line<'static>> = Vec::new();
            if !heading.is_empty() {
                lines.push(Line::from(Span::styled(
                    format!("  {heading}"),
                    Style::new().fg(Color::White).bold(),
                )));
                lines.push(Line::default());
            }
            let width = rows
                .iter()
                .map(|(name, _)| name.chars().count())
                .max()
                .unwrap_or(0);
            for (name, detail) in rows {
                lines.push(Line::from(vec![
                    Span::styled(format!("  {name:<width$}  "), Style::new()),
                    Span::styled(detail.clone(), Style::new().dim()),
                ]));
            }
            lines.push(Line::default());
            let mut buttons: Vec<Span<'static>> = Vec::new();
            for (at, action) in [yes, no].into_iter().enumerate() {
                let style = match at == button {
                    true => Style::new().fg(HIGHLIGHT).bold().reversed(),
                    false => Style::new(),
                };
                buttons.push(Span::styled(format!("  {action}  "), style));
                buttons.push(Span::raw(" "));
            }
            lines.push(Line::from(buttons));
            render(terminal, height, keys, "", |frame, area| {
                frame.render_widget(Paragraph::new(lines.clone()), area);
            })?;
            let Some(key) = read()? else { continue };
            match key {
                KeyCode::Left | KeyCode::Char('h') => button = button.saturating_sub(1),
                KeyCode::Right | KeyCode::Char('l') => button = (button + 1).min(1),
                KeyCode::Enter => return Ok(button == 0),
                KeyCode::Esc | KeyCode::Char('q') => return Ok(false),
                _ => {}
            }
        })
    })
}

pub fn confirm(question: &str, yes: &str, no: &str) -> Result<Option<bool>, Error> {
    confirm_current(question, yes, no, true)
}

pub fn confirm_current(
    question: &str,
    yes: &str,
    no: &str,
    current: bool,
) -> Result<Option<bool>, Error> {
    confirm_choice(question, yes, no, current, EITHER_CANCEL)
}

pub fn confirm_or_no(question: &str, yes: &str, no: &str) -> Result<bool, Error> {
    confirm_current_or_no(question, yes, no, true)
}

pub fn confirm_current_or_no(
    question: &str,
    yes: &str,
    no: &str,
    current: bool,
) -> Result<bool, Error> {
    Ok(confirm_choice(question, yes, no, current, EITHER)?.unwrap_or(false))
}

fn confirm_choice(
    question: &str,
    yes: &str,
    no: &str,
    current: bool,
    keys: &str,
) -> Result<Option<bool>, Error> {
    let options = [Choice::new(yes, ""), Choice::new(no, "")];
    let chosen = inline(height(options.len()), |terminal| {
        pick(terminal, question, &options, keys, usize::from(!current))
    })?;
    Ok(chosen.map(|chosen| chosen == 0))
}

pub fn multi(question: &str, options: &[Choice], on: &[usize]) -> Result<Answer, Error> {
    if options.iter().any(|choice| !choice.group.is_empty()) {
        let rows = nodes(options).len();
        return inline(height(rows) + 2, |terminal| {
            nest(terminal, question, options, on)
        });
    }
    inline(height(options.len()), |terminal| {
        toggle(terminal, question, options, on)
    })
}

pub(crate) fn pick<B: Backend>(
    terminal: &mut ratatui::Terminal<B>,
    question: &str,
    options: &[Choice],
    hint: &str,
    selected: usize,
) -> Result<Option<usize>, Error> {
    match pick_in(terminal, question, options, hint, selected, None)? {
        Picked::Chosen(chosen) => Ok(chosen),
        // `pick_in` asks to reopen only when it watches a height. `pick` passes none.
        Picked::Reopen(_) => Ok(None),
    }
}

pub(crate) fn pick_in<B: Backend>(
    terminal: &mut ratatui::Terminal<B>,
    question: &str,
    options: &[Choice],
    hint: &str,
    selected: usize,
    reopen_above: Option<u16>,
) -> Result<Picked, Error> {
    let mut show_hidden = options.get(selected).is_some_and(|choice| choice.hidden);
    let reveal = hidden_key(options);
    let legend = legend_with_hidden(hint, 'h', reveal);
    let mut state = {
        let (kept, rows) = visible(options, false, show_hidden);
        let at = kept.iter().position(|at| *at == selected).unwrap_or(0);
        initial_state(&rows, at)
    };
    let mut finished: Option<Picked> = None;
    loop {
        let (kept, rows) = visible(options, false, show_hidden);
        render(
            terminal,
            height(rows.len()),
            &legend,
            question,
            |frame, area| draw(frame, area, question, &rows, None, &legend, &mut state),
        )?;
        if let Some(done) = finished.take() {
            return Ok(done);
        }
        let Some(key) = read()? else {
            if reopen_above.is_some_and(grew) {
                let at = state.selected().and_then(|row| kept.get(row)).copied();
                return Ok(Picked::Reopen(at.unwrap_or(selected)));
            }
            continue;
        };
        match key {
            KeyCode::Enter => {
                let at = state.selected().and_then(|row| kept.get(row)).copied();
                match at {
                    Some(at) if !available(options, at) => {}
                    Some(at) => {
                        freeze(Kept::Answered);
                        finished = Some(Picked::Chosen(Some(at)));
                    }
                    None => {
                        freeze(Kept::Cancelled);
                        finished = Some(Picked::Chosen(None));
                    }
                }
            }
            KeyCode::Esc | KeyCode::Char('q') => {
                freeze(Kept::Cancelled);
                finished = Some(Picked::Chosen(None));
            }
            KeyCode::Char('h') if reveal.is_some() => {
                let held = state.selected().and_then(|row| kept.get(row)).copied();
                show_hidden = !show_hidden;
                reselect(&mut state, held, &visible(options, false, show_hidden).0);
            }
            code => {
                let from = state.selected();
                move_by(code, &mut state, rows.len());
                skip_spacers(code, &rows, &mut state, from);
            }
        }
    }
}

pub(crate) fn initial_state(options: &[Choice], selected: usize) -> ListState {
    let mut state = ListState::default().with_selected(Some(selected));
    skip_spacers(KeyCode::Down, options, &mut state, Some(selected));
    state
}

fn passed_over(options: &[Choice], at: usize) -> bool {
    options
        .get(at)
        .is_some_and(|row| row.label.is_empty() || row.heading)
}

pub(crate) fn skip_spacers(
    code: KeyCode,
    options: &[Choice],
    state: &mut ListState,
    from: Option<usize>,
) {
    let step = match code {
        KeyCode::Home => KeyCode::Down,
        KeyCode::End => KeyCode::Up,
        code => code,
    };
    for _ in 0..options.len() {
        let Some(at) = state.selected() else { return };
        if !passed_over(options, at) {
            break;
        }
        move_by(step, state, options.len());
        if state.selected() == Some(at) {
            break;
        }
    }
    if state.selected().is_some_and(|at| passed_over(options, at)) {
        state.select(from);
    }
    if let Some(at) = state.selected() {
        let top = (0..at)
            .rev()
            .take_while(|&above| passed_over(options, above))
            .last()
            .unwrap_or(at);
        if state.offset() > top {
            *state.offset_mut() = top;
        }
    }
}

pub(crate) fn toggle<B: Backend>(
    terminal: &mut ratatui::Terminal<B>,
    question: &str,
    options: &[Choice],
    held: &[usize],
) -> Result<Answer, Error> {
    let mut state = ListState::default().with_selected(Some(0));
    let mut on: Vec<usize> = held.to_vec();
    let mut hide = false;
    let mut show_hidden = false;
    let dimmed = options.iter().any(|choice| choice.dim);
    let reveal = hidden_key(options);
    let mut finished: Option<Answer> = None;
    loop {
        let (kept, rows) = visible(options, hide, show_hidden);
        let marked: Vec<usize> = kept
            .iter()
            .enumerate()
            .filter(|(_, at)| on.contains(at))
            .map(|(row, _)| row)
            .collect();
        let legend = match (dimmed, hide) {
            (false, _) => TOGGLE,
            (true, false) => TOGGLE_HIDE,
            (true, true) => TOGGLE_SHOW,
        };
        let legend = legend_with_hidden(legend, 'h', reveal);
        render(
            terminal,
            height(rows.len()),
            &legend,
            question,
            |frame, area| {
                draw(
                    frame,
                    area,
                    question,
                    &rows,
                    Some(&marked),
                    &legend,
                    &mut state,
                )
            },
        )?;
        if let Some(done) = finished.take() {
            return Ok(done);
        }
        let Some(key) = read()? else { continue };
        match key {
            KeyCode::Enter => {
                freeze(Kept::Answered);
                finished = Some(Answer::Chosen(on.clone()));
            }
            KeyCode::Char(' ') => match state.selected().and_then(|row| kept.get(row)) {
                Some(at) if available(options, *at) => flip(&mut on, *at, options),
                _ => {}
            },
            KeyCode::Tab if dimmed => {
                let held = state.selected().and_then(|row| kept.get(row)).copied();
                hide = !hide;
                reselect(&mut state, held, &visible(options, hide, show_hidden).0);
            }
            KeyCode::Char('h') if reveal.is_some() => {
                let held = state.selected().and_then(|row| kept.get(row)).copied();
                show_hidden = !show_hidden;
                reselect(&mut state, held, &visible(options, hide, show_hidden).0);
            }
            KeyCode::Esc | KeyCode::Char('q') => {
                freeze(Kept::Cancelled);
                finished = Some(Answer::Cancelled);
            }
            code => move_by(code, &mut state, kept.len()),
        }
    }
}

pub(crate) fn hidden_key(options: &[Choice]) -> Option<&str> {
    let first = options.iter().find(|choice| choice.hidden)?;
    Some(first.reveal.as_deref().unwrap_or("toggle hidden"))
}

pub(crate) fn legend_with_hidden(legend: &str, key: char, reveal: Option<&str>) -> String {
    match reveal {
        Some(reveal) => with_hidden_key(legend, key, reveal),
        None => legend.to_string(),
    }
}

pub(crate) fn with_hidden_key(legend: &str, key: char, reveal: &str) -> String {
    let item = format!(" \u{2022} {key} {reveal}");
    let joined = match legend.rfind(" \u{2022} Esc cancel") {
        Some(at) => format!("{}{item}{}", &legend[..at], &legend[at..]),
        None => format!("{legend}{item}"),
    };
    if joined.chars().count() <= usize::from(NARROWEST) {
        return joined;
    }
    // The Esc hint is the one item the legend can lose without hiding a key the user needs.
    match joined.rfind(" \u{2022} Esc cancel") {
        Some(at) => joined[..at].to_string(),
        None => joined,
    }
}

pub(crate) fn reselect(state: &mut ListState, held: Option<usize>, next: &[usize]) {
    let at = held
        .and_then(|held| next.iter().position(|at| *at == held))
        .unwrap_or_else(|| state.selected().unwrap_or(0));
    state.select(match next.is_empty() {
        true => None,
        false => Some(at.min(next.len() - 1)),
    });
}

pub(crate) fn visible(
    options: &[Choice],
    hide: bool,
    show_hidden: bool,
) -> (Vec<usize>, Vec<Choice>) {
    let kept: Vec<usize> = (0..options.len())
        .filter(|at| (show_hidden || !options[*at].hidden) && (!hide || !options[*at].dim))
        .collect();
    let rows = kept
        .iter()
        .map(|at| {
            let mut row = options[*at].clone();
            if row.hidden {
                row.dim = true;
            }
            row.parent = row
                .parent
                .and_then(|parent| kept.iter().position(|held| *held == parent));
            row
        })
        .collect();
    (kept, rows)
}

pub(crate) fn available(options: &[Choice], at: usize) -> bool {
    options.get(at).is_some_and(|choice| choice.available)
}

pub(crate) fn flip(on: &mut Vec<usize>, at: usize, options: &[Choice]) {
    if let Some(held) = on.iter().position(|held| *held == at) {
        on.remove(held);
        return;
    }
    let parent = options[at].parent;
    on.retain(|held| Some(*held) != parent && options[*held].parent != Some(at));
    on.push(at);
}

pub(crate) fn branch(options: &[Choice], at: usize) -> &'static str {
    let Some(parent) = options[at].parent else {
        return "";
    };
    match options[at + 1..]
        .iter()
        .any(|choice| choice.parent == Some(parent))
    {
        true => "\u{251c}\u{2500} ",
        false => "\u{2514}\u{2500} ",
    }
}

pub(crate) fn move_by(code: KeyCode, state: &mut ListState, len: usize) {
    match code {
        KeyCode::Up | KeyCode::Char('k') => state.select_previous(),
        KeyCode::Down | KeyCode::Char('j') => state.select_next(),
        KeyCode::Home => state.select_first(),
        KeyCode::End => state.select_last(),
        _ => {}
    }
    if let (Some(at), Some(last)) = (state.selected(), len.checked_sub(1)) {
        state.select(Some(at.min(last)));
    }
}

pub(crate) fn draw(
    frame: &mut Frame,
    area: Rect,
    question: &str,
    options: &[Choice],
    on: Option<&[usize]>,
    hint_text: &str,
    state: &mut ListState,
) {
    let heading = head_row(question);
    let [head, body, foot] = Layout::vertical([
        Constraint::Length(u16::from(!heading.is_empty())),
        Constraint::Min(1),
        Constraint::Length(1),
    ])
    .areas(area);

    if !heading.is_empty() {
        let mut spans = vec![Span::styled(
            heading.to_string(),
            Style::new().fg(ACCENT).bold(),
        )];
        if answered() {
            let taken: Vec<&str> = match on {
                Some(on) => on.iter().map(|at| options[*at].label.as_str()).collect(),
                None => state
                    .selected()
                    .map(|at| options[at].label.as_str())
                    .into_iter()
                    .collect(),
            };
            spans.push(Span::styled(
                format!("  {}", taken.join(", ")),
                Style::new().fg(KEPT_ANSWER),
            ));
        }
        frame.render_widget(Line::from(spans), head);
    }

    let selected = state.selected().filter(|_| !frozen());
    let line = |at: usize| {
        let choice = &options[at];
        let mark = match on {
            None => "",
            Some(on) if on.contains(&at) => "[x] ",
            Some(_) => "[ ] ",
        };
        let row = match (choice.heading, choice.dim) {
            (true, _) => Style::new().fg(Color::White).bold(),
            (false, true) => Style::new().dim(),
            (false, false) if choice.warning => Style::new().fg(AMBER).bold(),
            (false, false) => Style::new(),
        };
        let pointer = match (choice.heading, selected == Some(at)) {
            (true, _) => "",
            (false, true) => "> ",
            (false, false) => "  ",
        };
        let mut spans = vec![
            Span::styled(pointer, row),
            Span::styled(mark, row),
            Span::styled(branch(options, at), row),
        ];
        match choice.tint {
            true => spans.extend(tinted(&choice.label)),
            false => spans.push(Span::styled(choice.label.clone(), row)),
        }
        spans.push(Span::raw("  "));
        spans.push(Span::styled(choice.detail.clone(), Style::new().dim()));
        Line::from(spans)
    };
    let items: Vec<ListItem> = (0..options.len())
        .map(|at| ListItem::new(line(at)))
        .collect();
    let rows = items.len();
    let placed = match boxed() {
        true => set_in(body, &items, rows),
        false => body,
    };
    let marked = overflows(rows, usize::from(placed.height));
    let listed = match marked {
        true => Rect {
            y: placed.y + 1,
            height: placed.height - 2,
            ..placed
        },
        false => placed,
    };
    let pin = pinned(options, state, usize::from(listed.height));
    let listed = match pin {
        Some(at) => {
            frame.render_widget(
                line(at),
                Rect {
                    height: 1,
                    ..listed
                },
            );
            Rect {
                y: listed.y + 1,
                height: listed.height - 1,
                ..listed
            }
        }
        None => listed,
    };
    let highlight = match frozen() {
        true => Style::new(),
        false => Style::new().fg(HIGHLIGHT).bold(),
    };
    frame.render_stateful_widget(
        List::new(items)
            .highlight_spacing(HighlightSpacing::Never)
            .highlight_style(highlight),
        listed,
        state,
    );
    if marked {
        // The pinned heading row stays drawn above the list.
        // The up marker does not count it as a hidden row.
        let above = state.offset() - usize::from(pin.is_some());
        let below = rows.saturating_sub(state.offset() + usize::from(listed.height));
        markers(frame, placed, "  ", above, below);
    }
    frame.render_widget(
        Line::from(hint(hint_row(hint_text), state, listed.height, rows).dim()),
        foot,
    );
}

/// ratatui moves a list offset only while it renders the list.
/// The pinned heading depends on the top row before that render.
/// This function therefore moves the offset itself and returns the heading for the first list row.
pub(crate) fn pinned(options: &[Choice], state: &mut ListState, height: usize) -> Option<usize> {
    if options.len() <= height || height < 2 {
        return None;
    }
    let selected = state.selected();
    let settle = |offset: usize, room: usize| {
        let offset = match selected {
            Some(at) if at < offset => at,
            Some(at) if at >= offset + room => at + 1 - room,
            _ => offset,
        };
        offset.min(options.len() - room)
    };
    let heading = |top: usize| match options[top].heading {
        true => None,
        false => options[..top].iter().rposition(|choice| choice.heading),
    };
    let full = settle(state.offset(), height);
    *state.offset_mut() = full;
    heading(full)?;
    let top = settle(full, height - 1);
    *state.offset_mut() = top;
    heading(top)
}

/// The two marker rows need at least one list row between them.
pub(crate) fn overflows(rows: usize, room: usize) -> bool {
    rows > room && room >= 3
}

pub(crate) fn markers(frame: &mut Frame, area: Rect, indent: &str, above: usize, below: usize) {
    for (count, arrow, y) in [
        (above, "\u{2191}", area.y),
        (below, "\u{2193}", area.y + area.height - 1),
    ] {
        if count > 0 {
            frame.render_widget(
                Line::from(format!("{indent}{arrow} {count} more").dim()),
                Rect {
                    y,
                    height: 1,
                    ..area
                },
            );
        }
    }
}

pub(crate) fn hint(hint: &str, state: &ListState, height: u16, rows: usize) -> String {
    let seen = (state.offset() + usize::from(height)).min(rows);
    match seen < rows || state.offset() > 0 {
        true => format!("{hint}  {seen} of {rows}"),
        false => hint.to_string(),
    }
}
