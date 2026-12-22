use crate::ui::cells::*;
use crate::ui::choose::*;
use crate::ui::chrome::*;
use crate::ui::layout::*;
use crate::ui::menu::*;
use crate::ui::partition_bar::*;
use crate::ui::review::*;
use crate::ui::term::*;
use crate::ui::SUB_KEYS;
use crate::Error;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::Rect;
use ratatui::Frame;

#[derive(Clone, Default)]
pub(crate) struct Annotation {
    pub(crate) columns: Vec<Cell>,
    pub(crate) about: Option<String>,
    pub(crate) optional: bool,
    pub(crate) disabled: bool,
}

pub struct Field {
    pub label: String,
    pub kind: Kind,
    pub(crate) annotation: Annotation,
}

pub enum Kind {
    Text {
        value: String,
        placeholder: Option<String>,
        default: Option<String>,
        change: bool,
    },
    Secret {
        value: String,
        alert: bool,
        placeholder: Option<String>,
        again: bool,
    },
    Pick {
        options: Vec<Choice>,
        at: Option<usize>,
        change: bool,
        always: bool,
        placeholder: Option<String>,
    },
    Measure {
        value: String,
        unit: String,
    },
    Fixed {
        value: String,
    },
    Action {
        value: String,
        placeholder: Option<String>,
    },
    Gap,
    Table {
        column: String,
        headings: Vec<String>,
        widths: Vec<usize>,
        rows: Vec<Vec<Cell>>,
        selectable: Vec<bool>,
        menus: Vec<Vec<MenuItem>>,
        cursor: usize,
        focused: bool,
        chosen: bool,
    },
}

impl Field {
    fn of(label: &str, kind: Kind) -> Self {
        Self {
            label: label.to_string(),
            kind,
            annotation: Annotation::default(),
        }
    }

    pub fn text(label: &str, value: &str) -> Self {
        Self::of(
            label,
            Kind::Text {
                value: value.to_string(),
                placeholder: None,
                default: None,
                change: false,
            },
        )
    }

    /// The form returns `Filled::Changed` when the user leaves the row with a changed value.
    pub fn text_change(label: &str, value: &str) -> Self {
        Self::of(
            label,
            Kind::Text {
                value: value.to_string(),
                placeholder: None,
                default: None,
                change: true,
            },
        )
    }

    pub fn columns(mut self, cells: Vec<Cell>) -> Self {
        if let Some(held) = self.annotation_mut() {
            held.columns = cells;
        }
        self
    }

    pub fn about(mut self, about: &str) -> Self {
        if let Some(held) = self.annotation_mut() {
            held.about = Some(about.to_string());
        }
        self
    }

    /// An empty value counts as answered.
    pub fn optional(mut self) -> Self {
        if let Some(held) = self.annotation_mut() {
            held.optional = true;
        }
        self
    }

    pub fn disabled(mut self) -> Self {
        if let Some(held) = self.annotation_mut() {
            held.disabled = true;
        }
        self
    }

    pub fn is_disabled(&self) -> bool {
        self.annotation().is_some_and(|held| held.disabled)
    }

    pub(crate) fn annotation(&self) -> Option<&Annotation> {
        (!matches!(self.kind, Kind::Table { .. } | Kind::Gap)).then_some(&self.annotation)
    }

    fn annotation_mut(&mut self) -> Option<&mut Annotation> {
        (!matches!(self.kind, Kind::Table { .. } | Kind::Gap)).then_some(&mut self.annotation)
    }

    /// The form row repeats the secret row directly above it. The form refuses to submit until the two rows match.
    pub fn again(mut self) -> Self {
        if let Kind::Secret { again, .. } = &mut self.kind {
            *again = true;
        }
        self
    }

    pub fn placeholder(mut self, placeholder: &str) -> Self {
        if let Kind::Text {
            placeholder: held, ..
        }
        | Kind::Secret {
            placeholder: held, ..
        }
        | Kind::Action {
            placeholder: held, ..
        }
        | Kind::Pick {
            placeholder: held, ..
        } = &mut self.kind
        {
            *held = Some(placeholder.to_string());
        }
        self
    }

    /// If the user leaves the text row empty, then the form answers with this default.
    /// Every other field ignores it.
    pub fn default_value(mut self, default: &str) -> Self {
        if let Kind::Text { default: held, .. } = &mut self.kind {
            *held = Some(default.to_string());
        }
        self
    }

    pub fn secret(label: &str, value: &str) -> Self {
        Self::of(
            label,
            Kind::Secret {
                value: value.to_string(),
                alert: false,
                placeholder: None,
                again: false,
            },
        )
    }

    pub fn pick(label: &str, options: Vec<Choice>, at: Option<usize>) -> Self {
        Self::of(
            label,
            Kind::Pick {
                options,
                at,
                change: false,
                always: false,
                placeholder: None,
            },
        )
    }

    /// The form returns `Filled::Changed` when the user leaves the row with a changed value.
    pub fn pick_change(label: &str, options: Vec<Choice>, at: Option<usize>) -> Self {
        Self::of(
            label,
            Kind::Pick {
                options,
                at,
                change: true,
                always: false,
                placeholder: None,
            },
        )
    }

    pub fn radio(label: &str, options: Vec<Choice>, at: Option<usize>) -> Self {
        Self::of(
            label,
            Kind::Pick {
                options,
                at,
                change: true,
                always: true,
                placeholder: None,
            },
        )
    }

    pub fn measure(label: &str, value: &str, unit: &str) -> Self {
        Self::of(
            label,
            Kind::Measure {
                value: value.to_string(),
                unit: unit.to_string(),
            },
        )
    }

    pub fn fixed(label: &str, value: &str) -> Self {
        Self::of(
            label,
            Kind::Fixed {
                value: value.to_string(),
            },
        )
    }

    pub fn action(label: &str, value: &str) -> Self {
        Self::of(
            label,
            Kind::Action {
                value: value.to_string(),
                placeholder: None,
            },
        )
    }

    pub fn gap() -> Self {
        Self::of("", Kind::Gap)
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "each parameter fills one field of `Kind::Table`"
    )]
    pub fn table(
        label: &str,
        column: &str,
        headings: &[&str],
        widths: &[usize],
        rows: Vec<Vec<Cell>>,
        selectable: Vec<bool>,
        menus: Vec<Vec<MenuItem>>,
        cursor: usize,
        focused: bool,
        chosen: bool,
    ) -> Self {
        Self::of(
            label,
            Kind::Table {
                column: column.to_string(),
                headings: headings.iter().map(|heading| heading.to_string()).collect(),
                widths: widths.to_vec(),
                cursor: cursor.min(rows.len().saturating_sub(1)),
                focused,
                rows,
                selectable,
                menus,
                chosen,
            },
        )
    }

    fn answered(&self) -> bool {
        match &self.kind {
            Kind::Table { chosen, .. } => *chosen,
            Kind::Pick { at, .. } => at.is_some(),
            Kind::Text { .. }
            | Kind::Secret { .. }
            | Kind::Measure { .. }
            | Kind::Fixed { .. }
            | Kind::Action { .. }
            | Kind::Gap => {
                !self.value().is_empty() || self.annotation().is_some_and(|held| held.optional)
            }
        }
    }

    pub(crate) fn status(&self) -> (bool, &'static str) {
        if self.is_disabled() {
            return (true, "\u{00b7}");
        }
        match self.answered() {
            true => (true, "\u{2713}"),
            false => (false, "?"),
        }
    }

    pub(crate) fn answerable(&self) -> bool {
        !matches!(self.kind, Kind::Fixed { .. } | Kind::Gap)
    }

    pub fn value(&self) -> String {
        match &self.kind {
            Kind::Text { value, default, .. } => match value.is_empty() {
                true => default.clone().unwrap_or_default(),
                false => value.clone(),
            },
            Kind::Secret { value, .. }
            | Kind::Measure { value, .. }
            | Kind::Fixed { value, .. }
            | Kind::Action { value, .. } => value.clone(),
            Kind::Pick { options, at, .. } => at
                .and_then(|at| options.get(at))
                .map(|choice| choice.label.clone())
                .unwrap_or_default(),
            Kind::Table { .. } | Kind::Gap => String::new(),
        }
    }

    pub(crate) fn shown(&self) -> String {
        match &self.kind {
            Kind::Secret { value, .. } if frozen() && !value.is_empty() => "*".repeat(KEPT_MASK),
            Kind::Secret { value, .. } if !revealed() && !value.is_empty() => {
                "*".repeat(value.chars().count())
            }
            Kind::Secret {
                value,
                placeholder: Some(placeholder),
                ..
            } if value.is_empty() => placeholder.clone(),
            Kind::Action {
                value,
                placeholder: Some(placeholder),
            } if value.is_empty() => placeholder.clone(),
            Kind::Pick {
                at: None,
                placeholder: Some(placeholder),
                ..
            } => placeholder.clone(),
            Kind::Measure { value, .. } => match value.parse::<f64>() {
                Ok(number) => format!("{number:.1}"),
                Err(_) => value.clone(),
            },
            Kind::Text {
                value,
                placeholder,
                default,
                ..
            } => match value.is_empty() {
                true => placeholder
                    .clone()
                    .or_else(|| default.clone())
                    .unwrap_or_default(),
                false => value.clone(),
            },
            Kind::Table { .. } => String::new(),
            Kind::Secret { .. }
            | Kind::Pick { .. }
            | Kind::Fixed { .. }
            | Kind::Action { .. }
            | Kind::Gap => self.value(),
        }
    }

    pub(crate) fn typing(&self) -> String {
        match &self.kind {
            Kind::Secret { value, .. } if !revealed() => "*".repeat(value.chars().count()),
            Kind::Measure { value, .. } | Kind::Text { value, .. } => value.clone(),
            Kind::Secret { .. }
            | Kind::Pick { .. }
            | Kind::Fixed { .. }
            | Kind::Action { .. }
            | Kind::Gap
            | Kind::Table { .. } => self.value(),
        }
    }

    pub(crate) fn push(&mut self, letter: char) {
        match &mut self.kind {
            Kind::Text { value, .. } | Kind::Secret { value, .. } => value.push(letter),
            Kind::Measure { value, .. } if letter.is_ascii_digit() => value.push(letter),
            Kind::Measure { .. }
            | Kind::Pick { .. }
            | Kind::Fixed { .. }
            | Kind::Action { .. }
            | Kind::Table { .. }
            | Kind::Gap => {}
        }
    }

    pub(crate) fn pop(&mut self) {
        match &mut self.kind {
            Kind::Text { value, .. } | Kind::Secret { value, .. } | Kind::Measure { value, .. } => {
                value.pop();
            }
            Kind::Pick { .. }
            | Kind::Fixed { .. }
            | Kind::Action { .. }
            | Kind::Table { .. }
            | Kind::Gap => {}
        }
    }
}

pub enum Filled {
    Took(usize),
    Opened(usize),
    Changed(usize),
    Table {
        row: usize,
        item: Option<usize>,
        child: Option<usize>,
    },
    Left,
}

pub enum HeaderLine {
    Section(String),
    Row(String),
    Pair(String, String),
    Good(String, String),
    Warn(String, String),
    Placement {
        holes: Vec<Hole>,
        offset: usize,
        size: usize,
        available: String,
    },
}

#[cfg_attr(
    not(feature = "test-support"),
    expect(unreachable_pub, reason = "ui::testing re-exports it as FormMode")
)]
pub enum Mode {
    Rows,
    Typing,
    Open(usize),
    Table,
    TableMenu { open: Option<usize>, cursor: usize },
}

pub(crate) fn leaves_changed(
    field: &Field,
    row: usize,
    entered: Option<&(usize, String)>,
    key: KeyCode,
) -> bool {
    matches!(field.kind, Kind::Text { change: true, .. })
        && matches!(
            key,
            KeyCode::Enter | KeyCode::Esc | KeyCode::Up | KeyCode::Down
        )
        && entered.is_some_and(|(at, was)| *at == row && *was != field.value())
}

pub(crate) fn form_frame_rows(lines: usize) -> u16 {
    to_cells(lines + 1)
}

pub fn opens_at(shown: &[usize], field: usize) -> usize {
    shown.iter().position(|at| *at == field).unwrap_or(0)
}

#[expect(
    clippy::too_many_arguments,
    reason = "each parameter is distinct form state that the calling command owns"
)]
#[expect(
    clippy::too_many_lines,
    clippy::excessive_nesting,
    reason = "the key loop dispatches on the mode and then the key inside one terminal closure"
)]
pub fn form(
    fields: &mut [Field],
    actions: &[&str],
    blocked: impl Fn(&[Field]) -> Option<String>,
    invalid: impl Fn(&[Field]) -> Vec<usize>,
    shown: impl Fn(&[Field]) -> Vec<usize>,
    keys: &str,
    header: &[HeaderLine],
    sections: &[(usize, &str)],
    start: usize,
    visited: &mut Vec<usize>,
) -> Result<Filled, Error> {
    let drawn = {
        let visible = shown(fields);
        let (lines, _, _) = laid_out(
            fields,
            &visible,
            opens_at(&visible, start),
            0,
            &Mode::Rows,
            actions,
            blocked(fields).as_deref(),
            false,
            header,
            sections,
        );
        lines.len()
    };
    let sizing = Sizing::of(fields);
    let mut wanted = Sizing::wanted(drawn);
    let mut session = Session::new(fields, &shown(fields), start);
    loop {
        let room = room();
        let view = sizing.view(room, wanted);
        let opened_at = rows();
        let reopened = inline(view, |terminal| {
            let Session {
                mut cursor,
                mut button,
                mut mode,
                mut tried,
                mut caret,
                mut entered,
            } = std::mem::take(&mut session);
            let mut finished: Option<Filled> = None;
            loop {
                let visible = shown(fields);
                cursor = cursor.min(match actions.is_empty() {
                    true => visible.len().saturating_sub(1),
                    false => visible.len(),
                });
                let at_row = visible.get(cursor).copied();
                if !matches!(mode, Mode::Typing) {
                    entered = at_row.map(|row| (row, fields[row].value()));
                }
                if matches!(mode, Mode::Rows) {
                    if let Some(row) = at_row {
                        if let Kind::Pick { always: true, .. } = &fields[row].kind {
                            mode = opened(&fields[row]);
                        }
                    }
                }
                let flagged = alerted(fields, visited, &invalid);
                let unmatched = unmatched_pairs(fields, visited, tried);
                for (at, field) in fields.iter_mut().enumerate() {
                    if let Kind::Secret { alert, .. } = &mut field.kind {
                        *alert =
                            flagged.get(at).copied().unwrap_or(false) || unmatched.contains(&at);
                    }
                }
                // Unmatched secret pairs block the submit without a message because the red rows show the user the reason.
                let blocked = blocked(fields).or_else(|| (!pairs_match(fields)).then(String::new));
                CARET.with(|step| step.set(caret));
                let (lines, focus, tail) = laid_out(
                    fields,
                    &visible,
                    cursor,
                    button,
                    &mode,
                    actions,
                    blocked.as_deref(),
                    tried,
                    header,
                    sections,
                );
                if room.is_some() {
                    let now = Sizing::wanted(lines.len());
                    if sizing.view(room, now) != view {
                        wanted = now;
                        break;
                    }
                }
                let keys = match mode {
                    Mode::Open(_) | Mode::Table | Mode::TableMenu { .. } => SUB_KEYS,
                    Mode::Rows | Mode::Typing => keys,
                };
                render(
                    terminal,
                    form_frame_rows(lines.len()),
                    keys,
                    "",
                    |frame, area| {
                        sheet_of(frame, area, &lines, keys, focus, tail);
                        if let (Mode::TableMenu { open, cursor }, Some(row)) = (&mode, at_row) {
                            draw_table_menu(frame, area, fields, row, *open, *cursor);
                        }
                        BACKDROP
                            .with(|saved| *saved.borrow_mut() = Some(frame.buffer_mut().clone()));
                    },
                )?;
                if let Some(done) = finished.take() {
                    return Ok(Some(done));
                }
                let key = match matches!(mode, Mode::Typing) && !caret_frozen() {
                    true => read_for(CARET_TICK_MS)?,
                    false => read()?,
                };
                let Some(key) = key else {
                    if room.is_some() && usize::from(view) < wanted && grew(opened_at) {
                        break;
                    }
                    caret = caret.wrapping_add(1);
                    continue;
                };
                let Some(row) = at_row else {
                    match key {
                        KeyCode::Esc | KeyCode::Char('q') => {
                            end(&mut finished, Filled::Left);
                            continue;
                        }
                        KeyCode::Up | KeyCode::Char('k') => cursor = cursor.saturating_sub(1),
                        KeyCode::Left => button = button.saturating_sub(1),
                        KeyCode::Right => {
                            button = (button + 1).min(actions.len().saturating_sub(1))
                        }
                        KeyCode::Enter if button > 0 || blocked.is_none() => {
                            end(&mut finished, Filled::Took(button));
                            continue;
                        }
                        KeyCode::Enter => tried = true,
                        _ => {}
                    }
                    continue;
                };
                let mut leave: Option<bool> = None;
                match &mut mode {
                    Mode::Typing if leaves_changed(&fields[row], row, entered.as_ref(), key) => {
                        mark_visited(visited, row);
                        let next = match key {
                            KeyCode::Enter | KeyCode::Down => visible.get(cursor + 1),
                            KeyCode::Up => cursor.checked_sub(1).and_then(|at| visible.get(at)),
                            _ => None,
                        };
                        LEFT_FOR.with(|left| left.set(next.copied()));
                        return Ok(Some(Filled::Changed(row)));
                    }
                    Mode::Typing => match key {
                        KeyCode::Enter => {
                            mark_visited(visited, row);
                            if matches!(fields[row].kind, Kind::Measure { .. }) {
                                return Ok(Some(Filled::Changed(row)));
                            }
                            let next = onward(fields, &visible, &mut cursor);

                            if cursor == visible.len() && actions.is_empty() {
                                if blocked.is_none() {
                                    end(&mut finished, Filled::Took(0));
                                    continue;
                                }
                                tried = true;
                            }
                            mode = next;
                        }
                        KeyCode::Esc => {
                            mark_visited(visited, row);
                            mode = Mode::Rows;
                        }
                        KeyCode::Up => {
                            mark_visited(visited, row);
                            mode = backward(fields, &visible, &mut cursor);
                        }
                        KeyCode::Down => {
                            mark_visited(visited, row);
                            mode = onward(fields, &visible, &mut cursor);
                        }
                        KeyCode::Backspace => fields[row].pop(),
                        KeyCode::Char(letter) => fields[row].push(letter),
                        _ => {}
                    },
                    Mode::Open(at) => {
                        let Kind::Pick {
                            options,
                            change,
                            always,
                            ..
                        } = &fields[row].kind
                        else {
                            mode = Mode::Rows;
                            continue;
                        };
                        let (change, always) = (*change, *always);
                        match key {
                            KeyCode::Enter => {
                                let taken = *at;
                                if available(options, taken) {
                                    if let Kind::Pick { at: held, .. } = &mut fields[row].kind {
                                        *held = Some(taken);
                                    }
                                    if change {
                                        return Ok(Some(Filled::Changed(row)));
                                    }
                                    mode = onward(fields, &shown(fields), &mut cursor);
                                }
                            }
                            KeyCode::Esc | KeyCode::Char('q') => match always {
                                true => {
                                    end(&mut finished, Filled::Left);
                                    continue;
                                }
                                false => mode = Mode::Rows,
                            },
                            KeyCode::Up | KeyCode::Char('k') => {
                                match option_step(options, *at, false) {
                                    Some(next) => *at = next,
                                    None => leave = Some(false),
                                }
                            }
                            KeyCode::Down | KeyCode::Char('j') => {
                                match option_step(options, *at, true) {
                                    Some(next) => *at = next,
                                    None => leave = Some(true),
                                }
                            }
                            _ => {}
                        }
                    }
                    Mode::Table => {
                        let Kind::Table {
                            selectable,
                            menus,
                            cursor: table_cursor,
                            ..
                        } = &mut fields[row].kind
                        else {
                            mode = Mode::Rows;
                            continue;
                        };
                        match key {
                            KeyCode::Esc | KeyCode::Char('q') => mode = Mode::Rows,
                            KeyCode::Up | KeyCode::Char('k') => {
                                match table_step(selectable.as_slice(), *table_cursor, false) {
                                    Some(next) => *table_cursor = next,
                                    None => leave = Some(false),
                                }
                            }
                            KeyCode::Down | KeyCode::Char('j') => {
                                match table_step(selectable.as_slice(), *table_cursor, true) {
                                    Some(next) => *table_cursor = next,
                                    None => leave = Some(true),
                                }
                            }
                            KeyCode::Enter => {
                                match menus.get(*table_cursor).map(Vec::as_slice).unwrap_or(&[]) {
                                    [] => {
                                        return Ok(Some(Filled::Table {
                                            row: *table_cursor,
                                            item: None,
                                            child: None,
                                        }))
                                    }
                                    _ => {
                                        mode = Mode::TableMenu {
                                            open: None,
                                            cursor: 0,
                                        }
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    Mode::TableMenu { open, cursor } => {
                        let Kind::Table {
                            menus,
                            cursor: table_at,
                            ..
                        } = &fields[row].kind
                        else {
                            mode = Mode::Rows;
                            continue;
                        };
                        let items = menus.get(*table_at).map(Vec::as_slice).unwrap_or(&[]);
                        let visible = menu_rows(items, *open);
                        match key {
                            KeyCode::Esc | KeyCode::Char('q') => match open {
                                Some(was) => {
                                    let was = *was;
                                    *open = None;
                                    *cursor = menu_rows(items, *open)
                                        .iter()
                                        .position(|(at, _)| *at == was)
                                        .unwrap_or(0);
                                }
                                None => mode = Mode::Table,
                            },
                            KeyCode::Enter => {
                                let Some(&(item, child)) = visible.get(*cursor) else {
                                    continue;
                                };
                                if child.is_some() || items[item].children.is_empty() {
                                    return Ok(Some(Filled::Table {
                                        row: *table_at,
                                        item: Some(item),
                                        child,
                                    }));
                                }
                                match *open {
                                    Some(was) if was == item => {
                                        *open = None;
                                        *cursor = menu_rows(items, *open)
                                            .iter()
                                            .position(|(at, _)| *at == item)
                                            .unwrap_or(0);
                                    }
                                    _ => {
                                        *open = Some(item);
                                        *cursor = menu_rows(items, *open)
                                            .iter()
                                            .position(|(at, child)| *at == item && child.is_none())
                                            .unwrap_or(0);
                                    }
                                }
                            }
                            KeyCode::Up | KeyCode::Char('k') => *cursor = cursor.saturating_sub(1),
                            KeyCode::Down | KeyCode::Char('j') => {
                                *cursor = (*cursor + 1).min(visible.len().saturating_sub(1))
                            }
                            _ => {}
                        }
                    }
                    Mode::Rows => match key {
                        KeyCode::Char(letter)
                            if fields[row].is_disabled() && !matches!(letter, 'q' | 'j' | 'k') => {}
                        KeyCode::Backspace | KeyCode::Enter if fields[row].is_disabled() => {}
                        KeyCode::Char(letter)
                            if matches!(
                                fields[row].kind,
                                Kind::Text { .. } | Kind::Secret { .. } | Kind::Measure { .. }
                            ) =>
                        {
                            let takes = !matches!(fields[row].kind, Kind::Measure { .. })
                                || letter.is_ascii_digit();
                            match takes {
                                true => {
                                    fields[row].push(letter);
                                    mode = Mode::Typing;
                                }
                                false if letter == 'q' => {
                                    end(&mut finished, Filled::Left);
                                    continue;
                                }
                                false => {}
                            }
                        }
                        KeyCode::Backspace
                            if matches!(
                                fields[row].kind,
                                Kind::Text { .. } | Kind::Secret { .. } | Kind::Measure { .. }
                            ) =>
                        {
                            fields[row].pop();
                            mode = Mode::Typing;
                        }
                        KeyCode::Esc | KeyCode::Char('q') => {
                            end(&mut finished, Filled::Left);
                            continue;
                        }
                        KeyCode::Up | KeyCode::Char('k') => {
                            mode = backward(fields, &visible, &mut cursor)
                        }
                        KeyCode::Down | KeyCode::Char('j') => {
                            mode = onward(fields, &visible, &mut cursor)
                        }
                        KeyCode::Enter if matches!(fields[row].kind, Kind::Action { .. }) => {
                            return Ok(Some(Filled::Opened(row)))
                        }
                        KeyCode::Enter if matches!(fields[row].kind, Kind::Table { .. }) => {
                            if let Kind::Table {
                                selectable, cursor, ..
                            } = &mut fields[row].kind
                            {
                                *cursor = first_selectable(selectable);
                            }
                            mode = Mode::Table;
                        }
                        KeyCode::Enter => mode = opened(&fields[row]),
                        _ => {}
                    },
                }
                if let Some(down) = leave {
                    mode = match down {
                        true => onward(fields, &shown(fields), &mut cursor),
                        false => backward(fields, &shown(fields), &mut cursor),
                    };
                }
            }
            session = Session {
                cursor,
                button,
                mode,
                tried,
                caret,
                entered,
            };
            Ok(None)
        })?;
        if let Some(filled) = reopened {
            return Ok(filled);
        }
    }
}

pub(crate) struct Sizing {
    least: usize,
}

impl Sizing {
    pub(crate) fn of(fields: &[Field]) -> Self {
        let least = fields
            .iter()
            .map(|field| match &field.kind {
                Kind::Table { rows, .. } => rows.len() + 1,
                Kind::Text { .. }
                | Kind::Secret { .. }
                | Kind::Pick { .. }
                | Kind::Measure { .. }
                | Kind::Fixed { .. }
                | Kind::Action { .. }
                | Kind::Gap => 1,
            })
            .sum::<usize>()
            + 3;
        Self { least }
    }

    fn wanted(drawn: usize) -> usize {
        usize::from(form_frame_rows(drawn)) + 1
    }

    pub(crate) fn view(&self, room: Option<usize>, wanted: usize) -> u16 {
        match (OVERLAY.with(std::cell::Cell::get), room) {
            (Some((_, height)), _) => to_cells(self.least).max(height),
            (None, Some(room)) => to_cells(wanted.min(room.max(self.least))),
            (None, None) => to_cells(self.least),
        }
    }
}

struct Session {
    cursor: usize,
    button: usize,
    mode: Mode,
    tried: bool,
    caret: u8,
    entered: Option<(usize, String)>,
}

impl Session {
    fn new(fields: &[Field], visible: &[usize], start: usize) -> Self {
        let cursor = opens_at(visible, start);
        let mode = match visible.get(cursor).map(|row| &fields[*row].kind) {
            Some(Kind::Table { focused: true, .. }) => Mode::Table,
            _ => Mode::Rows,
        };
        Self {
            cursor,
            button: 0,
            mode,
            tried: false,
            caret: 0,
            entered: None,
        }
    }
}

impl Default for Session {
    fn default() -> Self {
        Self {
            cursor: 0,
            button: 0,
            mode: Mode::Rows,
            tried: false,
            caret: 0,
            entered: None,
        }
    }
}

const TREE_PREFIX: [char; 5] = ['\u{251c}', '\u{2514}', '\u{2500}', '\u{2502}', ' '];

pub(crate) fn draw_table_menu(
    frame: &mut Frame,
    area: Rect,
    fields: &[Field],
    row: usize,
    open: Option<usize>,
    cursor: usize,
) {
    let Some(Kind::Table {
        rows,
        menus,
        cursor: table_at,
        ..
    }) = fields.get(row).map(|field| &field.kind)
    else {
        return;
    };
    let items = menus.get(*table_at).map(Vec::as_slice).unwrap_or(&[]);
    let title = rows
        .get(*table_at)
        .and_then(|cells| cells.first())
        .map_or("", Cell::text)
        .trim_start_matches(TREE_PREFIX);
    menu_draw(frame, area, title, items, open, cursor);
}

pub(crate) fn onward(fields: &[Field], visible: &[usize], cursor: &mut usize) -> Mode {
    loop {
        *cursor = (*cursor + 1).min(visible.len());
        match visible.get(*cursor) {
            Some(row) if !fields[*row].answerable() => continue,
            _ => return landed(fields, visible, *cursor),
        }
    }
}

pub(crate) fn backward(fields: &[Field], visible: &[usize], cursor: &mut usize) -> Mode {
    loop {
        let above = cursor.saturating_sub(1);
        let at_top = above == *cursor;
        *cursor = above;
        match visible.get(*cursor) {
            Some(row) if !fields[*row].answerable() && !at_top => continue,
            _ => return landed(fields, visible, *cursor),
        }
    }
}

pub(crate) fn landed(fields: &[Field], visible: &[usize], cursor: usize) -> Mode {
    match visible.get(cursor) {
        Some(row) => match &fields[*row].kind {
            Kind::Pick { always: true, .. } => opened(&fields[*row]),
            Kind::Text { .. }
            | Kind::Secret { .. }
            | Kind::Pick { .. }
            | Kind::Measure { .. }
            | Kind::Fixed { .. }
            | Kind::Action { .. }
            | Kind::Gap
            | Kind::Table { .. } => Mode::Rows,
        },
        None => Mode::Rows,
    }
}

pub(crate) fn opened(field: &Field) -> Mode {
    match &field.kind {
        Kind::Pick { options, at, .. } => {
            options
                .iter()
                .position(|choice| !choice.hidden)
                .map_or(Mode::Rows, |first| {
                    Mode::Open(
                        at.filter(|at| options.get(*at).is_some_and(|choice| !choice.hidden))
                            .unwrap_or(first),
                    )
                })
        }
        Kind::Table { .. } => Mode::Table,
        Kind::Fixed { .. } | Kind::Action { .. } | Kind::Gap => Mode::Rows,
        Kind::Text { .. } | Kind::Secret { .. } | Kind::Measure { .. } => Mode::Typing,
    }
}

pub(crate) fn option_step(options: &[Choice], at: usize, down: bool) -> Option<usize> {
    let mut range: Box<dyn Iterator<Item = usize>> = match down {
        true => Box::new(at.saturating_add(1)..options.len()),
        false => Box::new((0..at).rev()),
    };
    range.find(|next| !options[*next].hidden)
}

pub(crate) fn table_step(selectable: &[bool], at: usize, down: bool) -> Option<usize> {
    let at = at.min(selectable.len().saturating_sub(1));
    let mut next = at;
    loop {
        let ahead = match down {
            true => next + 1,
            false => next.saturating_sub(1),
        };
        if ahead == next || ahead >= selectable.len() {
            return None;
        }
        next = ahead;
        if selectable.get(next).copied().unwrap_or(false) {
            return Some(next);
        }
    }
}

pub(crate) fn form_room() -> usize {
    match OVERLAY.with(std::cell::Cell::get) {
        Some((width, _)) => (width as usize).saturating_sub(2 + 2 * PAD_X as usize),
        None => (WIDEST.min(to_cells(width())) as usize)
            .saturating_sub(2 + 2 * PAD_X as usize + MARGIN as usize),
    }
}

/// A kept secret row hides the length of the secret in the terminal scrollback.
const KEPT_MASK: usize = 8;

thread_local! {
    static LEFT_FOR: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

/// The field that the user moved to when the form returned `Filled::Changed(changed)`.
/// A calling command that reopens the form there keeps the user's Enter, Up or Down.
pub fn reopen_at(changed: usize) -> usize {
    LEFT_FOR.with(std::cell::Cell::take).unwrap_or(changed)
}

/// The form keeps its last frame only on a return through `end`. A `Changed`, `Opened` or `Table` return is not final and keeps nothing.
fn end(finished: &mut Option<Filled>, filled: Filled) {
    freeze(match filled {
        Filled::Took(0) => Kept::Answered,
        _ => Kept::Cancelled,
    });
    *finished = Some(filled);
}

fn pairs(fields: &[Field]) -> impl Iterator<Item = (usize, usize)> + '_ {
    fields.iter().enumerate().skip(1).filter_map(|(at, field)| {
        matches!(field.kind, Kind::Secret { again: true, .. }).then_some((at - 1, at))
    })
}

pub(crate) fn pairs_match(fields: &[Field]) -> bool {
    pairs(fields).all(|(first, again)| fields[first].value() == fields[again].value())
}

pub(crate) fn unmatched_pairs(fields: &[Field], visited: &[usize], tried: bool) -> Vec<usize> {
    pairs(fields)
        .filter(|(first, again)| {
            let left = visited.contains(again) && !fields[*again].value().is_empty();
            (left || tried) && fields[*first].value() != fields[*again].value()
        })
        .flat_map(|(first, again)| [first, again])
        .collect()
}

fn mark_visited(visited: &mut Vec<usize>, row: usize) {
    if !visited.contains(&row) {
        visited.push(row);
    }
}

pub(crate) fn first_selectable(selectable: &[bool]) -> usize {
    selectable.iter().position(|ok| *ok).unwrap_or(0)
}

const CARET_TICK_MS: u64 = 120;

// The caret advances on a timer, so `BUILDC_CARET=static` freezes it for a stable snapshot.
pub(crate) fn caret_frozen() -> bool {
    std::env::var_os("BUILDC_CARET").is_some_and(|value| value == "static")
}
