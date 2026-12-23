use crate::message::{
    Ask, Choice, Chosen, Field, FromPlugin, Hello, HookInput, Progress, Question, ToPlugin, VERSION,
};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// After a cancel, the plugin program has this long to end before the library exits it with OVERRAN.
pub const CLEANUP: Duration = Duration::from_secs(60);

/// A plugin that the cleanup limit ended exits with this code. "timeout" exits with the same code.
pub const OVERRAN: i32 = 124;

struct Shared {
    cancelled: AtomicBool,
    cleanup: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    exit: fn(i32),
    limit: Duration,
}

impl Shared {
    fn clean_up_and_exit(&self, cleanup: Box<dyn FnOnce() + Send>) {
        cleanup();
        (self.exit)(0);
    }
}

#[derive(Debug, PartialEq)]
pub enum Error {
    /// The user cancelled or buildc closed the plugin's standard input.
    Cancelled,
    Refused(String),
    Broken(String),
    /// A tool or a change of the plugin program failed.
    Failed(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cancelled => f.write_str("the user cancelled"),
            Self::Refused(reason) => write!(f, "buildc refused the question: {reason}"),
            Self::Broken(said) | Self::Failed(said) => f.write_str(said),
        }
    }
}

impl std::error::Error for Error {}

impl From<String> for Error {
    fn from(said: String) -> Self {
        Self::Failed(said)
    }
}

#[derive(Debug, PartialEq)]
pub enum Filled {
    Text(String),
    Flag(bool),
}

pub struct Ui {
    terminal: bool,
    hook: Option<HookInput>,
    options: Map<String, Value>,
    out: Box<dyn Write + Send>,
    replies: Receiver<Result<ToPlugin, String>>,
    shared: Arc<Shared>,
}

impl Ui {
    pub fn connect() -> Result<Self, Error> {
        Self::over(
            std::io::BufReader::new(std::io::stdin()),
            Box::new(std::io::stdout()),
            |code| std::process::exit(code),
            CLEANUP,
        )
    }

    fn over(
        mut input: impl BufRead + Send + 'static,
        mut out: Box<dyn Write + Send>,
        exit: fn(i32),
        limit: Duration,
    ) -> Result<Self, Error> {
        let mut first = String::new();
        let read = input
            .read_line(&mut first)
            .map_err(|err| Error::Broken(format!("the plugin's stdin: {err}")))?;
        if read == 0 {
            return Err(Error::Broken(
                "stdin closed before buildc's first message; buildc runs this program as a plugin"
                    .to_string(),
            ));
        }
        let hello: Hello = serde_json::from_str(&first).map_err(|err| {
            Error::Broken(format!(
                "the first line on stdin is not buildc's first message: {err}"
            ))
        })?;
        if !hello.versions.contains(&VERSION) {
            return Err(Error::Broken(format!(
                "buildc {} supports plugin protocol {:?} and this plugin needs plugin protocol {VERSION}; update buildc",
                hello.buildc, hello.versions
            )));
        }
        let chosen = serde_json::to_string(&Chosen { v: VERSION })
            .expect("the version message serialises to JSON");
        send(&mut out, &chosen)?;
        let (replies_to, replies) = mpsc::channel();
        let shared = Arc::new(Shared {
            cancelled: AtomicBool::new(false),
            cleanup: Mutex::new(None),
            exit,
            limit,
        });
        let held = Arc::clone(&shared);
        std::thread::spawn(move || read_replies(input, &replies_to, &held));
        Ok(Self {
            terminal: hello.terminal,
            hook: hello.hook,
            options: hello.options,
            out,
            replies,
            shared,
        })
    }

    /// A user can answer a question.
    pub fn terminal(&self) -> bool {
        self.terminal
    }

    /// The cleanup runs on another thread when buildc cancels. The program exits 0 when the cleanup returns.
    /// If the cancel has already arrived, then the cleanup runs at once and this call does not return.
    /// A later call replaces the cleanup that an earlier call registered.
    pub fn on_cancel(&self, cleanup: impl FnOnce() + Send + 'static) {
        let mut held = self
            .shared
            .cleanup
            .lock()
            .expect("the cleanup lock is never held across a panic");
        if self.shared.cancelled.load(Ordering::SeqCst) {
            drop(held);
            self.shared.clean_up_and_exit(Box::new(cleanup));
            return;
        }
        *held = Some(Box::new(cleanup));
    }

    pub fn confirm(
        &mut self,
        id: &str,
        text: &str,
        yes: &str,
        no: &str,
        default: bool,
    ) -> Result<bool, Error> {
        let ask = Ask::Confirm {
            text: text.to_string(),
            yes: yes.to_string(),
            no: no.to_string(),
            default,
        };
        let answer = self.ask(id, ask)?;
        answer.as_bool().ok_or_else(|| wrong(id, &answer))
    }

    pub fn choose(
        &mut self,
        id: &str,
        text: &str,
        choices: Vec<Choice>,
        default: Option<&str>,
    ) -> Result<String, Error> {
        let ask = Ask::Choose {
            text: text.to_string(),
            choices,
            default: default.map(str::to_string),
        };
        self.text(id, ask)
    }

    pub fn multi(
        &mut self,
        id: &str,
        text: &str,
        choices: Vec<Choice>,
        default: Vec<String>,
    ) -> Result<Vec<String>, Error> {
        let ask = Ask::Multi {
            text: text.to_string(),
            choices,
            default,
        };
        let answer = self.ask(id, ask)?;
        answer
            .as_array()
            .and_then(|values| {
                values
                    .iter()
                    .map(|value| value.as_str().map(str::to_string))
                    .collect()
            })
            .ok_or_else(|| wrong(id, &answer))
    }

    pub fn line(
        &mut self,
        id: &str,
        text: &str,
        default: Option<&str>,
        placeholder: Option<&str>,
    ) -> Result<String, Error> {
        let ask = Ask::Line {
            text: text.to_string(),
            default: default.map(str::to_string),
            placeholder: placeholder.map(str::to_string),
        };
        self.text(id, ask)
    }

    pub fn secret(&mut self, id: &str, text: &str) -> Result<String, Error> {
        self.text(
            id,
            Ask::Secret {
                text: text.to_string(),
                twice: false,
            },
        )
    }

    /// buildc answers once the user types the same secret on both rows.
    pub fn secret_twice(&mut self, id: &str, text: &str) -> Result<String, Error> {
        self.text(
            id,
            Ask::Secret {
                text: text.to_string(),
                twice: true,
            },
        )
    }

    pub fn form(
        &mut self,
        id: &str,
        title: &str,
        fields: Vec<Field>,
    ) -> Result<BTreeMap<String, Filled>, Error> {
        let ask = Ask::Form {
            title: title.to_string(),
            fields,
        };
        let answer = self.ask(id, ask)?;
        answer
            .as_object()
            .and_then(|filled| {
                filled
                    .iter()
                    .map(|(field, value)| {
                        let value = match value {
                            Value::String(text) => Filled::Text(text.clone()),
                            Value::Bool(flag) => Filled::Flag(*flag),
                            _ => return None,
                        };
                        Some((field.clone(), value))
                    })
                    .collect()
            })
            .ok_or_else(|| wrong(id, &answer))
    }

    pub fn options(&self) -> &Map<String, Value> {
        &self.options
    }

    pub fn hook(&self) -> Option<&HookInput> {
        self.hook.as_ref()
    }

    /// A hook sends one answer as its last message.
    pub fn answer(&mut self, answer: Value) -> Result<(), Error> {
        self.message(&FromPlugin::Answer(answer))
    }

    pub fn note(&mut self, text: &str) -> Result<(), Error> {
        self.unless_cancelled()?;
        self.message(&FromPlugin::Note(text.to_string()))
    }

    pub fn progress(&mut self, progress: Progress) -> Result<(), Error> {
        self.unless_cancelled()?;
        self.message(&FromPlugin::Progress(progress))
    }

    fn unless_cancelled(&self) -> Result<(), Error> {
        match self.shared.cancelled.load(Ordering::SeqCst) {
            true => Err(Error::Cancelled),
            false => Ok(()),
        }
    }

    fn text(&mut self, id: &str, ask: Ask) -> Result<String, Error> {
        let answer = self.ask(id, ask)?;
        answer
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| wrong(id, &answer))
    }

    fn ask(&mut self, id: &str, ask: Ask) -> Result<Value, Error> {
        self.unless_cancelled()?;
        self.message(&FromPlugin::Question(Question {
            id: id.to_string(),
            ask,
        }))?;
        let other = |answered: &str| {
            Error::Broken(format!(
                "buildc answered question `{answered}` while question `{id}` was open"
            ))
        };
        match self.replies.recv() {
            Ok(Ok(ToPlugin::Answer {
                id: answered,
                answer,
            })) => match answered == id {
                true => Ok(answer),
                false => Err(other(&answered)),
            },
            Ok(Ok(ToPlugin::Refused {
                id: answered,
                refused,
            })) => match answered == id {
                true => Err(Error::Refused(refused)),
                false => Err(other(&answered)),
            },
            Ok(Ok(ToPlugin::Cancel)) | Err(_) => Err(Error::Cancelled),
            Ok(Err(said)) => Err(Error::Broken(said)),
        }
    }

    fn message(&mut self, message: &FromPlugin) -> Result<(), Error> {
        message.checked().map_err(Error::Broken)?;
        send(&mut self.out, &message.line())
    }
}

fn send(out: &mut Box<dyn Write + Send>, line: &str) -> Result<(), Error> {
    writeln!(out, "{line}")
        .and_then(|()| out.flush())
        .map_err(|err| Error::Broken(format!("the plugin's stdout: {err}")))
}

fn wrong(id: &str, answer: &Value) -> Error {
    Error::Broken(format!(
        "buildc's answer `{answer}` does not fit question `{id}`"
    ))
}

fn read_replies(
    mut input: impl BufRead,
    replies: &Sender<Result<ToPlugin, String>>,
    shared: &Arc<Shared>,
) {
    let mut line = String::new();
    loop {
        line.clear();
        let reply = match input.read_line(&mut line) {
            Ok(0) | Err(_) => Ok(ToPlugin::Cancel),
            Ok(_) => ToPlugin::parse(line.trim_end())
                .map_err(|err| format!("buildc sent a line that is no protocol message ({err})")),
        };
        if reply == Ok(ToPlugin::Cancel) {
            break;
        }
        if replies.send(reply).is_err() {
            return;
        }
    }
    shared.cancelled.store(true, Ordering::SeqCst);
    let (exit, limit) = (shared.exit, shared.limit);
    std::thread::spawn(move || {
        std::thread::sleep(limit);
        exit(OVERRAN);
    });
    let taken = shared
        .cleanup
        .lock()
        .expect("the cleanup lock is never held across a panic")
        .take();
    match taken {
        Some(cleanup) => {
            cleanup();
            replies.send(Ok(ToPlugin::Cancel)).ok();
            (shared.exit)(0);
        }
        None => {
            replies.send(Ok(ToPlugin::Cancel)).ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::FieldKind;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[derive(Clone, Default)]
    struct Written(Arc<Mutex<Vec<u8>>>);

    impl Write for Written {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0
                .lock()
                .expect("no test panics while it writes")
                .extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl Written {
        fn lines(&self) -> Vec<String> {
            let bytes = self
                .0
                .lock()
                .expect("no test panics while it reads")
                .clone();
            String::from_utf8(bytes)
                .expect("the plugin writes UTF-8")
                .lines()
                .map(str::to_string)
                .collect()
        }
    }

    const HELLO: &str = r#"{"buildc": "0.2.11", "versions": [1], "terminal": true}"#;

    fn connect(lines: &[&str]) -> (Result<Ui, Error>, Written, std::io::PipeWriter) {
        let (reader, mut buildc) = std::io::pipe().expect("the test opens a pipe");
        writeln!(buildc, "{}", lines.join("\n")).expect("the test writes to its own pipe");
        let written = Written::default();
        let ui = Ui::over(
            std::io::BufReader::new(reader),
            Box::new(written.clone()),
            |_| {},
            CLEANUP,
        );
        (ui, written, buildc)
    }

    #[test]
    fn the_options_of_the_first_message_reach_the_plugin() {
        let hello = r#"{"buildc": "0.2.11", "versions": [1], "terminal": true, "options": {"ram": "8G", "tpm": true}}"#;
        let (ui, _, _buildc) = connect(&[hello]);
        let ui = ui.expect("the plugin connects");
        assert_eq!(ui.options().get("tpm"), Some(&Value::Bool(true)));
        assert_eq!(ui.options().get("ram"), Some(&Value::from("8G")));
    }

    #[test]
    fn the_plugin_answers_buildc_first_message_with_its_version() {
        let (ui, written, _open) = connect(&[HELLO, r#"{"id": "go", "answer": true}"#]);
        assert!(ui.expect("the handshake succeeds").terminal());
        assert_eq!(written.lines()[0], r#"{"v":1}"#);
    }

    #[test]
    fn a_buildc_without_the_plugin_version_is_told_to_update() {
        let (ui, _, _open) =
            connect(&[r#"{"buildc": "9.0.0", "versions": [2], "terminal": true}"#]);
        let Err(Error::Broken(said)) = ui else {
            panic!("a plugin of version 1 cannot run under a buildc of version 2 alone");
        };
        assert!(said.contains("update buildc"), "{said}");
    }

    #[test]
    fn a_confirm_writes_its_question_and_returns_the_answer() {
        let (ui, written, _open) = connect(&[HELLO, r#"{"id": "go", "answer": false}"#]);
        let mut ui = ui.expect("the handshake succeeds");
        assert_eq!(
            ui.confirm(
                "go",
                "Build `deb` with `bootc`?",
                "Build with bootc",
                "Stop",
                true
            ),
            Ok(false)
        );
        let asked =
            FromPlugin::parse(&written.lines()[1]).expect("the plugin wrote a protocol line");
        assert!(matches!(
            asked,
            FromPlugin::Question(Question {
                ask: Ask::Confirm { default: true, .. },
                ..
            })
        ));
    }

    #[test]
    fn a_secret_asked_twice_says_twice_and_returns_the_answer() {
        let (ui, written, _open) = connect(&[HELLO, r#"{"id": "password", "answer": "hunter2"}"#]);
        let answer = ui
            .expect("the handshake succeeds")
            .secret_twice("password", "password")
            .expect("buildc answered the secret");
        assert_eq!(answer, "hunter2");
        assert!(
            written.lines()[1].contains(r#""twice":true"#),
            "{:?}",
            written.lines()
        );
    }

    #[test]
    fn a_form_returns_each_field_as_text_or_a_flag() {
        let (ui, _, _open) = connect(&[
            HELLO,
            r#"{"id": "account", "answer": {"user": "core", "admin": true}}"#,
        ]);
        let fields = vec![
            Field {
                id: "user".into(),
                label: "User".into(),
                kind: FieldKind::Line { default: None },
                about: None,
                optional: false,
            },
            Field {
                id: "admin".into(),
                label: "Admin".into(),
                kind: FieldKind::Confirm { default: false },
                about: None,
                optional: false,
            },
        ];
        let filled = ui
            .expect("the handshake succeeds")
            .form("account", "Login", fields)
            .expect("buildc answered the form");
        assert_eq!(filled["user"], Filled::Text("core".into()));
        assert_eq!(filled["admin"], Filled::Flag(true));
    }

    #[test]
    fn a_plugin_without_a_terminal_learns_it_from_buildc() {
        let (ui, _, _open) =
            connect(&[r#"{"buildc": "0.2.11", "versions": [1], "terminal": false}"#]);
        assert!(!ui.expect("the handshake succeeds").terminal());
    }

    #[test]
    fn a_choose_and_a_multi_return_the_values_that_buildc_sent() {
        let (ui, _, _open) = connect(&[
            HELLO,
            r#"{"id": "type", "answer": "raw"}"#,
            r#"{"id": "parts", "answer": ["efi", "root"]}"#,
        ]);
        let mut ui = ui.expect("the handshake succeeds");
        let choices = || {
            vec![Choice {
                value: "qcow2".into(),
                label: "qcow2".into(),
                about: None,
            }]
        };
        assert_eq!(
            ui.choose("type", "Type?", choices(), None),
            Ok("raw".into())
        );
        assert_eq!(
            ui.multi("parts", "Parts?", choices(), Vec::new()),
            Ok(vec!["efi".into(), "root".into()])
        );
    }

    #[test]
    fn a_note_and_a_progress_message_reach_buildc() {
        let (ui, written, _open) = connect(&[HELLO, r#"{"id": "go", "answer": true}"#]);
        let mut ui = ui.expect("the handshake succeeds");
        ui.note("started").expect("the note is sent");
        ui.progress(Progress {
            progress: "copy".into(),
            text: None,
            done: Some(1),
            total: Some(2),
            finished: false,
        })
        .expect("the progress is sent");
        let lines = written.lines();
        assert_eq!(
            FromPlugin::parse(&lines[1]),
            Ok(FromPlugin::Note("started".into()))
        );
        assert!(matches!(
            FromPlugin::parse(&lines[2]),
            Ok(FromPlugin::Progress(Progress { done: Some(1), .. }))
        ));
    }

    #[test]
    fn each_error_reads_as_a_sentence_for_the_user() {
        assert_eq!(Error::Cancelled.to_string(), "the user cancelled");
        assert_eq!(
            Error::Refused("no terminal".into()).to_string(),
            "buildc refused the question: no terminal"
        );
        assert_eq!(
            Error::Broken("the pipe closed".into()).to_string(),
            "the pipe closed"
        );
    }

    #[test]
    fn a_hook_reads_its_input_and_sends_one_answer() {
        let hello = r#"{"buildc": "0.2.11", "versions": [1], "terminal": false, "hook": {"hook": "check", "plugin": "lint", "enabled": [], "plan": "/plan/plan.json"}}"#;
        let (ui, written, _open) = connect(&[hello]);
        let mut ui = ui.expect("the handshake succeeds");
        let input = ui.hook().expect("buildc ran the plugin for a hook");
        assert_eq!(
            (input.hook, input.plugin.as_str()),
            (crate::message::Hook::Check, "lint")
        );
        ui.answer(serde_json::json!({"findings": []}))
            .expect("the answer is sent");
        assert_eq!(
            FromPlugin::parse(&written.lines()[1]),
            Ok(FromPlugin::Answer(serde_json::json!({"findings": []})))
        );
    }

    #[test]
    fn a_refused_question_returns_buildc_reason() {
        let (ui, _, _open) = connect(&[
            HELLO,
            r#"{"id": "pass", "refused": "no terminal answers this question and it has no default"}"#,
        ]);
        let refused = ui
            .expect("the handshake succeeds")
            .secret("pass", "Password");
        assert_eq!(
            refused,
            Err(Error::Refused(
                "no terminal answers this question and it has no default".into()
            ))
        );
    }

    #[test]
    fn an_answer_to_another_question_breaks_the_protocol() {
        let (ui, _, _open) = connect(&[HELLO, r#"{"id": "other", "answer": true}"#]);
        let broken = ui
            .expect("the handshake succeeds")
            .confirm("go", "Go?", "Yes", "No", true);
        assert!(matches!(broken, Err(Error::Broken(said)) if said.contains("`other`")));
    }

    #[test]
    fn a_cancel_runs_the_cleanup_and_ends_the_open_question() {
        let (reader, mut buildc) = std::io::pipe().expect("the test opens a pipe");
        writeln!(buildc, "{HELLO}").expect("the test writes to its own pipe");
        let written = Written::default();
        let mut ui = Ui::over(
            std::io::BufReader::new(reader),
            Box::new(written.clone()),
            |_| {},
            CLEANUP,
        )
        .expect("the handshake succeeds");
        let clean_up_and_exit = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&clean_up_and_exit);
        ui.on_cancel(move || flag.store(true, Ordering::SeqCst));
        writeln!(buildc, r#"{{"cancel": true}}"#).expect("the test writes to its own pipe");
        assert_eq!(
            ui.confirm("go", "Go?", "Yes", "No", true),
            Err(Error::Cancelled)
        );
        assert!(
            clean_up_and_exit.load(Ordering::SeqCst),
            "the cleanup runs before the open question ends"
        );
        assert_eq!(ui.line("next", "Next?", None, None), Err(Error::Cancelled));
        assert_eq!(
            written.lines().len(),
            2,
            "the plugin asks no question after the cancel"
        );
    }

    #[test]
    fn a_busy_plugin_with_no_cleanup_learns_of_the_cancel_from_its_next_note() {
        let (reader, mut buildc) = std::io::pipe().expect("the test opens a pipe");
        writeln!(buildc, "{HELLO}").expect("the test writes to its own pipe");
        let mut ui = Ui::over(
            std::io::BufReader::new(reader),
            Box::new(Written::default()),
            |_| {},
            CLEANUP,
        )
        .expect("the handshake succeeds");
        assert_eq!(ui.note("working"), Ok(()));
        writeln!(buildc, r#"{{"cancel": true}}"#).expect("the test writes to its own pipe");
        let since = std::time::Instant::now();
        while ui.unless_cancelled().is_ok() && since.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(ui.note("working"), Err(Error::Cancelled));
    }

    static EXITED: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);

    #[test]
    fn a_cleanup_registered_after_the_cancel_runs_at_once_and_the_plugin_exits_0() {
        let (ui, _, open) = connect(&[HELLO]);
        drop(open);
        let mut ui = ui.expect("the handshake succeeds");
        assert_eq!(
            ui.confirm("go", "Go?", "Yes", "No", true),
            Err(Error::Cancelled)
        );
        ui.shared = Arc::new(Shared {
            cancelled: AtomicBool::new(true),
            cleanup: Mutex::new(None),
            exit: |code| EXITED.store(code, Ordering::SeqCst),
            limit: CLEANUP,
        });
        let clean_up_and_exit = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&clean_up_and_exit);
        ui.on_cancel(move || flag.store(true, Ordering::SeqCst));
        assert!(clean_up_and_exit.load(Ordering::SeqCst));
        assert_eq!(EXITED.load(Ordering::SeqCst), 0);
    }

    static OVERRAN_AT: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);

    #[test]
    fn a_cleanup_that_hangs_still_ends_the_plugin_at_the_limit_after_the_cancel() {
        let (reader, mut buildc) = std::io::pipe().expect("the test opens a pipe");
        writeln!(buildc, "{HELLO}").expect("the test writes to its own pipe");
        let limit = Duration::from_secs(1);
        let ui = Ui::over(
            std::io::BufReader::new(reader),
            Box::new(Written::default()),
            |code| {
                OVERRAN_AT.store(code, Ordering::SeqCst);
            },
            limit,
        )
        .expect("the handshake succeeds");
        ui.on_cancel(|| std::thread::sleep(Duration::from_secs(4)));
        writeln!(buildc, r#"{{"cancel": true}}"#).expect("the test writes to its own pipe");
        let since = std::time::Instant::now();
        while OVERRAN_AT.load(Ordering::SeqCst) == -1 && since.elapsed() < 3 * limit {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(OVERRAN_AT.load(Ordering::SeqCst), OVERRAN);
        assert!(
            since.elapsed() < 2 * limit,
            "the limit counts from the cancel"
        );
    }

    #[test]
    fn a_broken_reply_from_buildc_breaks_the_question_and_cancels_nothing() {
        let (ui, _, _open) = connect(&[HELLO, "not json", r#"{"id": "go", "answer": true}"#]);
        let mut ui = ui.expect("the handshake succeeds");
        let broken = ui.confirm("go", "Go?", "Yes", "No", true);
        assert!(matches!(broken, Err(Error::Broken(said)) if said.contains("no protocol message")));
        assert_eq!(ui.confirm("go", "Go?", "Yes", "No", true), Ok(true));
    }

    #[test]
    fn the_end_of_stdin_counts_as_a_cancel() {
        let (ui, _, open) = connect(&[HELLO]);
        drop(open);
        assert_eq!(
            ui.expect("the handshake succeeds")
                .confirm("go", "Go?", "Yes", "No", true),
            Err(Error::Cancelled)
        );
    }

    #[test]
    fn a_question_with_a_control_character_is_never_sent() {
        let (ui, written, _open) = connect(&[HELLO, r#"{"id": "go", "answer": true}"#]);
        let broken =
            ui.expect("the handshake succeeds")
                .confirm("go", "Go\u{1b}[2J?", "Yes", "No", true);
        assert!(matches!(broken, Err(Error::Broken(said)) if said.contains("U+001B")));
        assert_eq!(written.lines().len(), 1);
    }
}
