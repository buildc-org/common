use crate::ui::choose::*;
use crate::ui::chrome::*;
use crate::Error;
use ratatui::backend::Backend;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::crossterm::terminal;
use ratatui::layout::Rect;
use ratatui::{DefaultTerminal, Frame, TerminalOptions, Viewport};
use std::io::IsTerminal;
use std::sync::OnceLock;

pub(crate) const NARROWEST: u16 = 80;

pub(crate) fn colour() -> bool {
    std::io::stdout().is_terminal()
}

pub fn width() -> usize {
    if !colour() {
        return usize::from(NARROWEST);
    }
    std::env::var("COLUMNS")
        .ok()
        .and_then(|cols| parse_width(&cols).map(usize::from))
        .or_else(|| {
            terminal::size()
                .map(|(cols, _)| usize::from(cols))
                .ok()
                .filter(|cols| *cols > 0)
        })
        .unwrap_or(usize::from(NARROWEST))
}

pub(crate) fn parse_width(width: &str) -> Option<u16> {
    width.parse().ok().filter(|width| *width > 0)
}

pub fn bold(text: &str) -> String {
    ratatui::crossterm::style::Stylize::bold(text).to_string()
}

/// A ratatui inline viewport scrolls the earlier terminal output up when the rows below the cursor are too few.
/// The whole window height is room for a view.
pub(crate) fn room() -> Option<usize> {
    if !colour() || CHROME.get().is_some() || OVERLAY.with(std::cell::Cell::get).is_some() {
        return None;
    }
    let (_, rows) = terminal::size().ok()?;
    Some(usize::from(rows))
}

thread_local! {
    /// The open inline view has this height. A frame drawn inside the view cannot be taller than the view.
    static OPENED: std::cell::Cell<Option<u16>> = const { std::cell::Cell::new(None) };
    static FROZEN: std::cell::Cell<Option<Kept>> = const { std::cell::Cell::new(None) };
    static LAST_ROW: std::cell::Cell<u16> = const { std::cell::Cell::new(0) };
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Kept {
    Answered,
    Cancelled,
}

/// The calling widget draws one more frame before it returns. That frame stays in the terminal scrollback.
pub(crate) fn freeze(kept: Kept) {
    if CHROME.get().is_none() && OVERLAY.with(std::cell::Cell::get).is_none() {
        FROZEN.with(|frozen| frozen.set(Some(kept)));
    }
}

pub(crate) fn frozen() -> bool {
    FROZEN.with(std::cell::Cell::get).is_some()
}

pub(crate) fn answered() -> bool {
    FROZEN.with(std::cell::Cell::get) == Some(Kept::Answered)
}

pub(crate) const FRAME_ROWS: usize = 2;

pub(crate) fn height(rows: usize) -> u16 {
    if let Some(opened) = OPENED.with(std::cell::Cell::get) {
        return to_cells(rows + FRAME_ROWS).min(opened);
    }
    let shown = match room() {
        Some(room) => rows.min(room.saturating_sub(FRAME_ROWS).max(1)),
        None => rows.min(VISIBLE),
    };
    to_cells(shown + FRAME_ROWS)
}

pub(crate) fn to_cells(count: usize) -> u16 {
    u16::try_from(count).unwrap_or(u16::MAX)
}

// An inline viewport needs a size before the first draw, so a terminal that reports none is given a default.
fn give_size() {
    if !unsized_tty(terminal::size().ok()) {
        return;
    }
    let size = libc::winsize {
        ws_row: 24,
        ws_col: NARROWEST,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    // SAFETY: `size` is a live, aligned `libc::winsize` for the ioctl call, so `TIOCSWINSZ` reads a valid structure through the pointer. The kernel checks the `STDOUT_FILENO` descriptor and returns an error when it does not name a terminal.
    unsafe { libc::ioctl(libc::STDOUT_FILENO, libc::TIOCSWINSZ, &size) };
}

pub(crate) fn unsized_tty(size: Option<(u16, u16)>) -> bool {
    !matches!(size, Some((cols, rows)) if cols > 0 && rows > 0)
}

pub(crate) static CHROME: OnceLock<String> = OnceLock::new();

pub fn own_screen(title: impl Into<String>) {
    let _ = CHROME.set(title.into());
}

pub(crate) fn open(height: u16) -> Result<DefaultTerminal, Error> {
    give_size();
    let viewport = match CHROME.get() {
        Some(_) => Viewport::Fullscreen,
        None => Viewport::Inline(height),
    };
    ratatui::try_init_with_options(TerminalOptions { viewport })
        .map_err(|err| Error::Failed(err.to_string()))
}

pub(crate) fn close(mut terminal: DefaultTerminal) {
    // A resize can move the inline view. `autoresize` finds the new area of the view before the clear below erases it.
    if let Err(err) = terminal.autoresize() {
        eprint!("the terminal could not be measured or cleared after a resize: {err}\r\nthe drawn lines may stay on screen and `clear` removes them\r\n");
    }
    let origin = terminal.get_frame().area().as_position();
    match FROZEN.with(|frozen| frozen.replace(None)) {
        Some(_) => {
            let last = origin.y + LAST_ROW.with(std::cell::Cell::get);
            let _ = terminal.set_cursor_position((0, last));
            // A blank row parts the kept frame from the output under it.
            print!("\r\n\r\n");
            let _ = std::io::Write::flush(&mut std::io::stdout());
        }
        None => {
            let _ = terminal.clear();
            let _ = terminal.set_cursor_position(origin);
        }
    }
    if let Err(err) = terminal.show_cursor() {
        eprint!("the cursor could not be shown again: {err}\r\n`tput cnorm` shows it\r\n");
    }
    if let Err(err) = terminal::disable_raw_mode() {
        eprint!("the terminal could not leave raw mode: {err}\r\n`stty sane` restores it\r\n");
    }
}

/// The view keeps the height it opens with because a ratatui inline viewport never changes its height.
pub(crate) fn inline<T>(
    height: u16,
    body: impl FnOnce(&mut DefaultTerminal) -> Result<T, Error>,
) -> Result<T, Error> {
    let mut terminal = open(height)?;
    let outer = OPENED.with(|opened| opened.replace(Some(height)));
    let outer_frozen = FROZEN.with(|frozen| frozen.replace(None));
    // The body's error returns only after `close` takes the terminal out of raw mode.
    let out = body(&mut terminal);
    OPENED.with(|opened| opened.set(outer));
    if out.is_err() {
        FROZEN.with(|frozen| frozen.set(None));
    }
    close(terminal);
    FROZEN.with(|frozen| frozen.set(outer_frozen));
    out
}

pub(crate) fn render<B: Backend>(
    terminal: &mut ratatui::Terminal<B>,
    rows: u16,
    keys: &str,
    head: &str,
    body: impl FnOnce(&mut Frame, Rect),
) -> Result<(), Error> {
    render_with_title(
        terminal,
        CHROME.get().map(String::as_str),
        rows,
        keys,
        head,
        body,
    )
}

pub(crate) fn render_with_title<B: Backend>(
    terminal: &mut ratatui::Terminal<B>,
    title: Option<&str>,
    rows: u16,
    keys: &str,
    head: &str,
    body: impl FnOnce(&mut Frame, Rect),
) -> Result<(), Error> {
    terminal
        .draw(|frame| {
            in_frame_box(has_box(title), || {
                let area = chrome(frame, title, head, rows, keys);
                body(frame, area);
            });
            if frozen() {
                LAST_ROW.with(|last| last.set(last_text_row(frame.buffer_mut())));
            }
        })
        .map(|_| ())
        .map_err(|err| Error::Failed(err.to_string()))
}

pub(crate) fn last_text_row(buffer: &ratatui::buffer::Buffer) -> u16 {
    let area = buffer.area;
    (0..area.height)
        .rev()
        .find(|row| {
            (0..area.width).any(|column| {
                buffer[(area.x + column, area.y + row)]
                    .symbol()
                    .chars()
                    .any(|letter| !letter.is_whitespace())
            })
        })
        .unwrap_or(0)
}

pub(crate) fn read_for(ms: u64) -> Result<Option<KeyCode>, Error> {
    let ready = event::poll(std::time::Duration::from_millis(ms)).map_err(|err| err.to_string())?;
    match ready {
        true => read(),
        false => Ok(None),
    }
}

pub(crate) fn revealed() -> bool {
    REVEAL.with(std::cell::Cell::get)
}

thread_local! {
    static RESIZED: std::cell::Cell<Option<u16>> = const { std::cell::Cell::new(None) };
}

pub(crate) fn grew(rows: u16) -> bool {
    RESIZED
        .with(|held| held.replace(None))
        .is_some_and(|now| now > rows)
}

pub(crate) fn rows() -> u16 {
    terminal::size().map_or(0, |(_, rows)| rows)
}

pub(crate) fn read() -> Result<Option<KeyCode>, Error> {
    let key = match event::read().map_err(|err| err.to_string())? {
        Event::Key(key) => key,
        Event::Resize(_, rows) => {
            RESIZED.with(|held| held.set(Some(rows)));
            return Ok(None);
        }
        _ => return Ok(None),
    };
    pressed(key)
}

pub(crate) fn pressed(key: KeyEvent) -> Result<Option<KeyCode>, Error> {
    // A terminal may report Alt as its own key event instead of as a modifier on another key.
    let alt = key.modifiers.contains(KeyModifiers::ALT)
        || matches!(
            key.code,
            KeyCode::Modifier(event::ModifierKeyCode::LeftAlt | event::ModifierKeyCode::RightAlt)
        );
    match key.kind {
        KeyEventKind::Press | KeyEventKind::Repeat if alt => {
            REVEAL.with(|reveal| reveal.set(true));
            return Ok(None);
        }
        KeyEventKind::Release if alt => {
            REVEAL.with(|reveal| reveal.set(false));
            return Ok(None);
        }
        KeyEventKind::Press | KeyEventKind::Repeat => {
            // If the terminal reports no key release, then the next key without Alt ends the Alt reveal.
            REVEAL.with(|reveal| reveal.set(false));
        }
        _ => return Ok(None),
    }
    if key.kind != KeyEventKind::Press {
        return Ok(None);
    }
    match key.code {
        // Raw mode stops the terminal from turning Ctrl-C into SIGINT.
        KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            Err(Error::Interrupted)
        }
        code => Ok(Some(code)),
    }
}
