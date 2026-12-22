use serde::{Deserialize, Serialize};
pub use serde_json::{Map, Value};

pub const VERSION: u32 = 1;

pub const MAX_LINE: usize = 64 * 1024;
/// Only an answer line may reach this length because a hook's answer carries whole generated files.
pub const MAX_ANSWER: usize = 16 * 1024 * 1024;
const MAX_TEXT: usize = 2000;
const MAX_CHOICES: usize = 200;
const MAX_FIELDS: usize = 50;

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Hello {
    /// buildc names its own version here.
    pub buildc: String,
    pub versions: Vec<u32>,
    /// A user can answer a question.
    pub terminal: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook: Option<HookInput>,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub options: Map<String, Value>,
}

#[derive(Debug, PartialEq, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Hook {
    Check,
    Generate,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct HookInput {
    pub hook: Hook,
    pub plugin: String,
    /// The repository enables these children under this plugin.
    pub enabled: Vec<String>,
    /// The plan lies read-only at this path inside the container.
    pub plan: String,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Chosen {
    pub v: u32,
}

impl Hello {
    pub fn line(&self) -> String {
        serde_json::to_string(self).expect("buildc's first message serialises to JSON")
    }
}

impl Chosen {
    pub fn parse(line: &str) -> Result<Self, String> {
        serde_json::from_str(line).map_err(|err| err.to_string())
    }
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Question {
    pub id: String,
    #[serde(flatten)]
    pub ask: Ask,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "ask", rename_all = "kebab-case")]
pub enum Ask {
    Confirm {
        text: String,
        yes: String,
        no: String,
        default: bool,
    },
    Choose {
        text: String,
        choices: Vec<Choice>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        default: Option<String>,
    },
    Multi {
        text: String,
        choices: Vec<Choice>,
        #[serde(default)]
        default: Vec<String>,
    },
    Line {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        default: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        placeholder: Option<String>,
    },
    Secret {
        text: String,
        #[serde(default, skip_serializing_if = "is_false")]
        twice: bool,
    },
    Form {
        title: String,
        fields: Vec<Field>,
    },
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    pub value: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Field {
    pub id: String,
    pub label: String,
    #[serde(flatten)]
    pub kind: FieldKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    #[serde(default)]
    pub optional: bool,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum FieldKind {
    Line {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        default: Option<String>,
    },
    Secret {
        /// buildc asks the secret on two rows and answers once both rows match.
        #[serde(default, skip_serializing_if = "is_false")]
        twice: bool,
    },
    /// The answer leaves this field out.
    Fixed {
        value: String,
    },
    Choose {
        choices: Vec<Choice>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        default: Option<String>,
    },
    Confirm {
        default: bool,
    },
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    pub progress: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub finished: bool,
}

#[derive(Debug, PartialEq)]
pub enum FromPlugin {
    Question(Question),
    Note(String),
    Progress(Progress),
    Answer(Value),
}

#[derive(Debug, PartialEq)]
pub enum ToPlugin {
    Answer { id: String, answer: Value },
    Refused { id: String, refused: String },
    Cancel,
}

impl FromPlugin {
    pub fn parse(line: &str) -> Result<Self, String> {
        if line.len() > MAX_ANSWER {
            return Err(format!(
                "a line holds {} bytes, more than {MAX_ANSWER}",
                line.len()
            ));
        }
        // The length check reads the raw line before the JSON parse.
        // Only a line that opens with the "answer" key may pass MAX_LINE.
        let answer_line = line
            .trim_start()
            .strip_prefix('{')
            .is_some_and(|rest| rest.trim_start().starts_with("\"answer\""));
        if !answer_line && line.len() > MAX_LINE {
            return Err(format!(
                "a line holds {} bytes, more than {MAX_LINE}",
                line.len()
            ));
        }
        let value: Value = serde_json::from_str(line).map_err(|err| err.to_string())?;
        if answer_line {
            let Value::Object(mut fields) = value else {
                return Err("the line is no JSON object".to_string());
            };
            return match fields.remove("answer") {
                Some(answer @ Value::Object(_)) if fields.is_empty() => Ok(Self::Answer(answer)),
                Some(Value::Object(_)) => {
                    Err("an answer line holds no key but `answer`".to_string())
                }
                _ => Err("`answer` is not an object".to_string()),
            };
        }
        let message = if value.get("ask").is_some() {
            Self::Question(serde_json::from_value(value).map_err(|err| err.to_string())?)
        } else if let Some(note) = value.get("note") {
            let note = note.as_str().ok_or("`note` is not a string")?;
            Self::Note(note.to_string())
        } else if value.get("progress").is_some() {
            Self::Progress(serde_json::from_value(value).map_err(|err| err.to_string())?)
        } else {
            return Err("the line is no question, note or progress message".to_string());
        };
        message.checked()?;
        Ok(message)
    }

    pub fn line(&self) -> String {
        let value = match self {
            Self::Question(question) => serde_json::to_value(question),
            Self::Note(note) => Ok(serde_json::json!({ "note": note })),
            Self::Progress(progress) => serde_json::to_value(progress),
            Self::Answer(answer) => Ok(serde_json::json!({ "answer": answer })),
        };
        value
            .expect("every message type serialises to JSON")
            .to_string()
    }

    pub(crate) fn checked(&self) -> Result<(), String> {
        match self {
            Self::Question(question) => {
                plain(&question.id)?;
                question.ask.checked()
            }
            Self::Note(note) => text(note),
            Self::Progress(progress) => {
                plain(&progress.progress)?;
                progress.text.as_deref().map_or(Ok(()), text)
            }
            Self::Answer(_) => Ok(()),
        }
    }
}

impl Ask {
    pub fn text(&self) -> &str {
        match self {
            Self::Confirm { text, .. }
            | Self::Choose { text, .. }
            | Self::Multi { text, .. }
            | Self::Line { text, .. }
            | Self::Secret { text, .. } => text,
            Self::Form { title, .. } => title,
        }
    }

    fn checked(&self) -> Result<(), String> {
        match self {
            Self::Confirm {
                text: said,
                yes,
                no,
                ..
            } => {
                text(said)?;
                text(yes)?;
                text(no)
            }
            Self::Choose {
                text: said,
                choices,
                default,
            } => {
                text(said)?;
                listed(choices)?;
                default
                    .as_deref()
                    .map_or(Ok(()), |value| offered(choices, value))
            }
            Self::Multi {
                text: said,
                choices,
                default,
            } => {
                text(said)?;
                listed(choices)?;
                default.iter().try_for_each(|value| offered(choices, value))
            }
            Self::Line {
                text: said,
                default,
                placeholder,
            } => {
                text(said)?;
                default.as_deref().map_or(Ok(()), text)?;
                placeholder.as_deref().map_or(Ok(()), text)
            }
            Self::Secret { text: said, .. } => text(said),
            Self::Form { title, fields } => {
                text(title)?;
                if fields.len() > MAX_FIELDS {
                    return Err(format!(
                        "a form holds {} fields, more than {MAX_FIELDS}",
                        fields.len()
                    ));
                }
                fields.iter().try_for_each(Field::checked)
            }
        }
    }
}

impl Field {
    fn checked(&self) -> Result<(), String> {
        plain(&self.id)?;
        text(&self.label)?;
        self.about.as_deref().map_or(Ok(()), text)?;
        match &self.kind {
            FieldKind::Line { default } => default.as_deref().map_or(Ok(()), text),
            FieldKind::Secret { .. } | FieldKind::Confirm { .. } => Ok(()),
            FieldKind::Fixed { value } => text(value),
            FieldKind::Choose { choices, default } => {
                listed(choices)?;
                default
                    .as_deref()
                    .map_or(Ok(()), |value| offered(choices, value))
            }
        }
    }
}

impl ToPlugin {
    pub fn parse(line: &str) -> Result<Self, String> {
        let value: Value = serde_json::from_str(line).map_err(|err| err.to_string())?;
        if value.get("cancel") == Some(&Value::Bool(true)) {
            return Ok(Self::Cancel);
        }
        let id = value
            .get("id")
            .and_then(Value::as_str)
            .ok_or("the line names no question `id`")?
            .to_string();
        if let Some(answer) = value.get("answer") {
            return Ok(Self::Answer {
                id,
                answer: answer.clone(),
            });
        }
        match value.get("refused").and_then(Value::as_str) {
            Some(refused) => Ok(Self::Refused {
                id,
                refused: refused.to_string(),
            }),
            None => Err(format!(
                "the line for question `{id}` holds no answer and no refusal"
            )),
        }
    }

    pub fn line(&self) -> String {
        match self {
            Self::Answer { id, answer } => serde_json::json!({ "id": id, "answer": answer }),
            Self::Refused { id, refused } => serde_json::json!({ "id": id, "refused": refused }),
            Self::Cancel => serde_json::json!({ "cancel": true }),
        }
        .to_string()
    }
}

fn offered(choices: &[Choice], value: &str) -> Result<(), String> {
    plain(value)?;
    match choices.iter().any(|choice| choice.value == value) {
        true => Ok(()),
        false => Err(format!("the default `{value}` names no choice")),
    }
}

fn listed(choices: &[Choice]) -> Result<(), String> {
    if choices.is_empty() {
        return Err("a question offers no choice".to_string());
    }
    if choices.len() > MAX_CHOICES {
        return Err(format!(
            "a question offers {} choices, more than {MAX_CHOICES}",
            choices.len()
        ));
    }
    choices.iter().try_for_each(|choice| {
        plain(&choice.value)?;
        text(&choice.label)?;
        choice.about.as_deref().map_or(Ok(()), text)
    })
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde's skip_serializing_if passes a reference"
)]
fn is_false(flag: &bool) -> bool {
    !flag
}

fn text(said: &str) -> Result<(), String> {
    if said.chars().count() > MAX_TEXT {
        return Err(format!("a text holds more than {MAX_TEXT} characters"));
    }
    plain(said)
}

/// A terminal draws no glyph for these characters. Each one can reorder, hide or break the text around it.
pub fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{061C}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}')
}

fn plain(said: &str) -> Result<(), String> {
    match said.chars().find(|c| hidden(*c)) {
        Some(c) => Err(format!(
            "a text holds the hidden character U+{:04X}",
            u32::from(c)
        )),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refusal(line: &str) -> String {
        FromPlugin::parse(line).expect_err("the line breaks the plugin protocol")
    }

    #[test]
    fn a_confirm_question_reads_back_as_it_was_written() {
        let line = r#"{"id": "go", "ask": "confirm", "text": "Build `deb` with `bootc`?", "yes": "Build with bootc", "no": "Stop", "default": true}"#;
        let message = FromPlugin::parse(line).expect("the confirm question parses");
        assert_eq!(
            message,
            FromPlugin::Question(Question {
                id: "go".into(),
                ask: Ask::Confirm {
                    text: "Build `deb` with `bootc`?".into(),
                    yes: "Build with bootc".into(),
                    no: "Stop".into(),
                    default: true,
                },
            })
        );
        assert_eq!(FromPlugin::parse(&message.line()), Ok(message));
    }

    #[test]
    fn a_form_field_carries_the_default_of_its_kind() {
        let line = r#"{"id": "account", "ask": "form", "title": "Login", "fields": [{"id": "user", "label": "User", "kind": "line", "default": "core"}, {"id": "admin", "label": "Admin", "kind": "confirm", "default": false, "optional": true}]}"#;
        let FromPlugin::Question(Question {
            ask: Ask::Form { fields, .. },
            ..
        }) = FromPlugin::parse(line).expect("the form parses")
        else {
            panic!("the line is a form question");
        };
        assert_eq!(
            fields[0].kind,
            FieldKind::Line {
                default: Some("core".into())
            }
        );
        assert_eq!(fields[1].kind, FieldKind::Confirm { default: false });
        assert!(fields[1].optional);
    }

    #[test]
    fn a_password_form_carries_a_fixed_user_and_a_secret_asked_twice() {
        let line = r#"{"id": "password", "ask": "form", "title": "Temporary user", "fields": [{"id": "user", "label": "user", "kind": "fixed", "value": "x"}, {"id": "password", "label": "password", "kind": "secret", "twice": true}]}"#;
        let message = FromPlugin::parse(line).expect("the form parses");
        let FromPlugin::Question(Question {
            ask: Ask::Form { fields, .. },
            ..
        }) = &message
        else {
            panic!("the line is a form question");
        };
        assert_eq!(fields[0].kind, FieldKind::Fixed { value: "x".into() });
        assert_eq!(fields[1].kind, FieldKind::Secret { twice: true });
        assert_eq!(FromPlugin::parse(&message.line()), Ok(message));
    }

    #[test]
    fn a_secret_field_without_twice_reads_as_asked_once_and_writes_no_twice() {
        let line = r#"{"id": "key", "ask": "form", "title": "Key", "fields": [{"id": "key", "label": "key", "kind": "secret"}]}"#;
        let message = FromPlugin::parse(line).expect("the form parses");
        assert!(!message.line().contains("twice"), "{}", message.line());
    }

    #[test]
    fn a_note_and_a_progress_message_need_no_answer() {
        assert_eq!(
            FromPlugin::parse(r#"{"note": "wrote out/deb/disk.qcow2"}"#),
            Ok(FromPlugin::Note("wrote out/deb/disk.qcow2".into()))
        );
        let progress = FromPlugin::parse(r#"{"progress": "copy", "finished": true}"#)
            .expect("the progress message parses");
        assert_eq!(FromPlugin::parse(&progress.line()), Ok(progress));
    }

    #[test]
    fn a_text_with_an_escape_sequence_is_refused() {
        assert!(refusal("{\"note\": \"\\u001b[2Jcleared\"}").contains("U+001B"));
    }

    #[test]
    fn a_text_with_a_bidirectional_override_is_refused() {
        assert!(refusal("{\"note\": \"abc\\u202edef\"}").contains("U+202E"));
    }

    #[test]
    fn a_text_with_a_zero_width_or_direction_mark_is_refused() {
        for mark in [
            "\\u200b", "\\u200f", "\\u061c", "\\u2028", "\\u2066", "\\ufeff",
        ] {
            let line = format!("{{\"note\": \"a{mark}b\"}}");
            assert!(refusal(&line).contains("hidden character"), "{mark}");
        }
    }

    #[test]
    fn a_question_with_too_many_choices_is_refused() {
        let choices: Vec<String> = (0..=MAX_CHOICES)
            .map(|n| format!(r#"{{"value": "v{n}", "label": "l{n}"}}"#))
            .collect();
        let line = format!(
            r#"{{"id": "pick", "ask": "choose", "text": "Pick", "choices": [{}]}}"#,
            choices.join(",")
        );
        assert!(refusal(&line).contains("choices"));
    }

    #[test]
    fn a_question_with_no_choice_is_refused() {
        assert!(
            refusal(r#"{"id": "pick", "ask": "choose", "text": "Pick", "choices": []}"#)
                .contains("no choice")
        );
    }

    #[test]
    fn a_default_that_names_no_choice_is_refused() {
        let choose = r#"{"id": "t", "ask": "choose", "text": "T", "choices": [{"value": "a", "label": "A"}], "default": "z"}"#;
        let multi = r#"{"id": "t", "ask": "multi", "text": "T", "choices": [{"value": "a", "label": "A"}], "default": ["a", "z"]}"#;
        let field = r#"{"id": "f", "ask": "form", "title": "T", "fields": [{"id": "k", "label": "K", "kind": "choose", "choices": [{"value": "a", "label": "A"}], "default": "z"}]}"#;
        for line in [choose, multi, field] {
            assert!(refusal(line).contains("`z` names no choice"), "{line}");
        }
    }

    #[test]
    fn a_form_with_too_many_fields_is_refused() {
        let fields: Vec<String> = (0..=MAX_FIELDS)
            .map(|n| format!(r#"{{"id": "f{n}", "label": "F", "kind": "secret"}}"#))
            .collect();
        let line = format!(
            r#"{{"id": "form", "ask": "form", "title": "T", "fields": [{}]}}"#,
            fields.join(",")
        );
        assert!(refusal(&line).contains("fields"));
    }

    #[test]
    fn a_text_longer_than_the_limit_is_refused() {
        let line = format!(r#"{{"note": "{}"}}"#, "a".repeat(MAX_TEXT + 1));
        assert!(refusal(&line).contains("characters"));
    }

    #[test]
    fn each_limit_admits_a_message_exactly_at_it() {
        let note = |text: &str| FromPlugin::parse(&format!(r#"{{"note": "{text}"}}"#));
        assert!(note(&"a".repeat(MAX_TEXT)).is_ok());
        let choices: Vec<String> = (0..MAX_CHOICES)
            .map(|n| format!(r#"{{"value": "v{n}", "label": "l{n}"}}"#))
            .collect();
        let line = format!(
            r#"{{"id": "pick", "ask": "choose", "text": "Pick", "choices": [{}]}}"#,
            choices.join(",")
        );
        assert!(FromPlugin::parse(&line).is_ok());
        let fields: Vec<String> = (0..MAX_FIELDS)
            .map(|n| format!(r#"{{"id": "f{n}", "label": "F", "kind": "secret"}}"#))
            .collect();
        let line = format!(
            r#"{{"id": "form", "ask": "form", "title": "T", "fields": [{}]}}"#,
            fields.join(",")
        );
        assert!(FromPlugin::parse(&line).is_ok());
    }

    #[test]
    fn a_line_exactly_at_the_line_limit_is_read() {
        let choice = r#"{"value": "v", "label": "l"}"#;
        let head = r#"{"id": "pick", "ask": "choose", "text": "Pick", "choices": ["#;
        let mut line = format!("{head}{choice}");
        while line.len() + 1 + choice.len() + 2 <= MAX_LINE {
            line.push(',');
            line.push_str(choice);
        }
        line.push_str("]}");
        line.push_str(&" ".repeat(MAX_LINE - line.len()));
        assert_eq!(line.len(), MAX_LINE);
        let refused =
            FromPlugin::parse(&line).expect_err("the line offers more choices than the limit");
        assert!(
            refused.contains("choices"),
            "the length check refused a line at the limit: {refused}"
        );
    }

    #[test]
    fn a_form_field_label_with_a_control_character_is_refused() {
        assert!(refusal("{\"id\": \"f\", \"ask\": \"form\", \"title\": \"T\", \"fields\": [{\"id\": \"a\", \"label\": \"\\u001b[1mA\", \"kind\": \"secret\"}]}").contains("U+001B"));
    }

    #[test]
    fn buildc_first_message_reads_back_as_it_was_written() {
        let hello = Hello {
            buildc: "0.2.11".into(),
            versions: vec![1],
            terminal: false,
            hook: Some(HookInput {
                hook: Hook::Generate,
                plugin: "greeting".into(),
                enabled: Vec::new(),
                plan: "/plan/plan.json".into(),
            }),
            options: Map::from_iter([
                ("ram".to_string(), Value::from("8G")),
                ("tpm".to_string(), Value::from(false)),
            ]),
        };
        assert_eq!(
            serde_json::from_str::<Hello>(&hello.line()).expect("the line parses"),
            hello
        );
    }

    #[test]
    fn a_form_shows_its_title_where_a_question_shows_its_text() {
        let line = Ask::Line {
            text: "Name?".into(),
            default: None,
            placeholder: None,
        };
        let form = Ask::Form {
            title: "Login".into(),
            fields: Vec::new(),
        };
        assert_eq!((line.text(), form.text()), ("Name?", "Login"));
    }

    #[test]
    fn a_hook_answer_reads_back_and_may_pass_the_line_limit() {
        let content = "a".repeat(MAX_LINE);
        let line = format!(
            r#"{{"answer": {{"files": [{{"path": "out/x.txt", "content": "{content}"}}]}}}}"#
        );
        let answer = FromPlugin::parse(&line).expect("an answer may pass the line limit");
        assert!(
            matches!(&answer, FromPlugin::Answer(value) if value["files"][0]["path"] == "out/x.txt")
        );
        assert_eq!(FromPlugin::parse(&answer.line()), Ok(answer));
    }

    #[test]
    fn an_answer_line_with_another_key_is_refused() {
        assert!(refusal(r#"{"answer": {"files": []}, "note": "x"}"#).contains("no key but"));
    }

    #[test]
    fn a_hook_answer_that_is_no_object_is_refused() {
        assert!(refusal(r#"{"answer": "done"}"#).contains("not an object"));
    }

    #[test]
    fn a_note_past_the_line_limit_is_still_refused() {
        let line = format!(r#"{{"note": "{}"}}"#, "a".repeat(MAX_LINE));
        assert!(refusal(&line).contains("bytes"));
    }

    #[test]
    fn a_line_that_is_no_message_is_refused() {
        assert!(refusal(r#"{"hello": 1}"#).contains("no question"));
        assert!(refusal("plain output").contains("expected"));
    }

    #[test]
    fn an_unknown_question_kind_is_refused() {
        assert!(refusal(r#"{"id": "x", "ask": "slider", "text": "T"}"#).contains("slider"));
    }

    #[test]
    fn buildc_sends_an_answer_a_refusal_or_a_cancel() {
        for reply in [
            ToPlugin::Answer {
                id: "go".into(),
                answer: Value::Bool(true),
            },
            ToPlugin::Refused {
                id: "go".into(),
                refused: "no terminal answers this question and it has no default".into(),
            },
            ToPlugin::Cancel,
        ] {
            assert_eq!(ToPlugin::parse(&reply.line()), Ok(reply));
        }
    }
}
