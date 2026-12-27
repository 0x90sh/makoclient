//! Server dialogs (1.21.6 and later): what a Show Dialog packet's NBT means.
//!
//! The format follows the Minecraft Wiki page "Dialog". Parsing is lenient about
//! what vanilla would reject (an unknown field is skipped) and strict about
//! size: every list is capped, nesting is capped, so a hostile server cannot
//! make the client allocate or recurse without limit. Nothing here runs an
//! action; the screen does that, and only on a click.

use mako_protocol::v774::nbt::Nbt;

pub const MAX_BODY: usize = 32;
pub const MAX_INPUTS: usize = 32;
pub const MAX_BUTTONS: usize = 64;
pub const MAX_OPTIONS: usize = 64;
pub const MAX_NESTING: usize = 4;
pub const MAX_TEXT_INPUT: usize = 4096;
const MAX_KEY: usize = 64;

pub const DEFAULT_BUTTON_WIDTH: i32 = 150;
pub const DEFAULT_WIDTH: i32 = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AfterAction {
    Close,
    None,
    WaitForResponse,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    RunCommand(String),
    SuggestCommand(String),
    OpenUrl(String),
    CopyToClipboard(String),
    Custom { id: String, payload: Option<Nbt> },
    ShowDialog(Nbt),
    DynamicRunCommand(String),
    DynamicCustom { id: String, additions: Option<Nbt> },
    ChangePage(i32),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Button {
    pub label: Nbt,
    pub tooltip: Option<Nbt>,
    pub width: i32,
    pub action: Option<Action>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Body {
    Plain {
        contents: Nbt,
        width: i32,
    },
    Item {
        id: String,
        count: i32,
        description: Option<Nbt>,
        width: i32,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct OptionEntry {
    pub id: String,
    pub display: Option<Nbt>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    Text {
        key: String,
        label: Nbt,
        width: i32,
        label_visible: bool,
        initial: String,
        max_length: usize,
        multiline_height: Option<i32>,
    },
    Boolean {
        key: String,
        label: Nbt,
        initial: bool,
        on_true: String,
        on_false: String,
    },
    SingleOption {
        key: String,
        label: Nbt,
        width: i32,
        label_visible: bool,
        options: Vec<OptionEntry>,
        initial: usize,
    },
    NumberRange {
        key: String,
        label: Nbt,
        width: i32,
        start: f64,
        end: f64,
        step: Option<f64>,
        initial: f64,
        label_format: String,
    },
}

impl Input {
    pub fn key(&self) -> &str {
        match self {
            Self::Text { key, .. }
            | Self::Boolean { key, .. }
            | Self::SingleOption { key, .. }
            | Self::NumberRange { key, .. } => key,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Notice {
        action: Button,
    },
    Confirmation {
        yes: Button,
        no: Button,
    },
    MultiAction {
        actions: Vec<Button>,
        columns: usize,
        exit: Option<Button>,
    },
    ServerLinks {
        columns: usize,
        button_width: i32,
        exit: Option<Button>,
    },
    DialogList {
        /// Inline dialogs only: an id or a tag names a registry entry we do not have.
        dialogs: Vec<Nbt>,
        columns: usize,
        button_width: i32,
        exit: Option<Button>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Dialog {
    pub title: Nbt,
    pub external_title: Option<Nbt>,
    pub body: Vec<Body>,
    pub inputs: Vec<Input>,
    pub can_close_with_escape: bool,
    pub after_action: AfterAction,
    pub kind: Kind,
}

fn text_field(tag: &Nbt, key: &str) -> Option<Nbt> {
    tag.get(key).cloned()
}

fn string(tag: &Nbt, key: &str) -> Option<String> {
    tag.get(key)?.as_str().map(str::to_owned)
}

fn number(tag: &Nbt, key: &str) -> Option<f64> {
    match tag.get(key)? {
        Nbt::Byte(v) => Some(f64::from(*v)),
        Nbt::Short(v) => Some(f64::from(*v)),
        Nbt::Int(v) => Some(f64::from(*v)),
        Nbt::Long(v) => Some(*v as f64),
        Nbt::Float(v) => Some(f64::from(*v)),
        Nbt::Double(v) => Some(*v),
        _ => None,
    }
}

fn boolean(tag: &Nbt, key: &str) -> Option<bool> {
    match tag.get(key)? {
        Nbt::Byte(v) => Some(*v != 0),
        Nbt::Int(v) => Some(*v != 0),
        _ => None,
    }
}

fn clamp_width(w: Option<f64>, default: i32, max: i32) -> i32 {
    w.map_or(default, |w| (w as i32).clamp(1, max))
}

/// An element that vanilla lets be one value or a list of them.
fn one_or_many(tag: &Nbt) -> Vec<&Nbt> {
    match tag {
        Nbt::List(items) => items.iter().collect(),
        other => vec![other],
    }
}

fn bare_id(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

pub fn parse_action(tag: &Nbt) -> Option<Action> {
    let kind = string(tag, "type").or_else(|| string(tag, "action"))?;
    Some(match bare_id(&kind) {
        "run_command" => Action::RunCommand(string(tag, "command")?),
        "suggest_command" => Action::SuggestCommand(string(tag, "command")?),
        "open_url" => Action::OpenUrl(string(tag, "url")?),
        "copy_to_clipboard" => Action::CopyToClipboard(string(tag, "value")?),
        "custom" => Action::Custom {
            id: string(tag, "id")?,
            payload: tag.get("payload").cloned(),
        },
        "show_dialog" => Action::ShowDialog(tag.get("dialog")?.clone()),
        "dynamic/run_command" => Action::DynamicRunCommand(string(tag, "template")?),
        "dynamic/custom" => Action::DynamicCustom {
            id: string(tag, "id")?,
            additions: tag.get("additions").cloned(),
        },
        "change_page" => Action::ChangePage(number(tag, "page")? as i32),
        _ => return None,
    })
}

fn parse_button(tag: &Nbt) -> Option<Button> {
    Some(Button {
        label: text_field(tag, "label")?,
        tooltip: text_field(tag, "tooltip"),
        width: clamp_width(number(tag, "width"), DEFAULT_BUTTON_WIDTH, 1024),
        action: tag.get("action").and_then(parse_action),
    })
}

fn ok_button() -> Button {
    Button {
        label: Nbt::Compound(vec![("translate".into(), Nbt::String("gui.ok".into()))]),
        tooltip: None,
        width: DEFAULT_BUTTON_WIDTH,
        action: None,
    }
}

fn parse_body(tag: &Nbt) -> Option<Body> {
    let kind = string(tag, "type")?;
    match bare_id(&kind) {
        "plain_message" => Some(Body::Plain {
            contents: text_field(tag, "contents")?,
            width: clamp_width(number(tag, "width"), DEFAULT_WIDTH, 1024),
        }),
        "item" => {
            let item = tag.get("item")?;
            let description = tag.get("description").map(|d| match d.get("contents") {
                Some(contents) => contents.clone(),
                None => d.clone(),
            });
            Some(Body::Item {
                id: string(item, "id")?,
                count: number(item, "count").map_or(1, |c| c as i32),
                description,
                width: clamp_width(number(tag, "width"), 16, 256),
            })
        }
        _ => None,
    }
}

fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= MAX_KEY
        && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn parse_input(tag: &Nbt) -> Option<Input> {
    let kind = string(tag, "type")?;
    let key = string(tag, "key").filter(|k| valid_key(k))?;
    let label = text_field(tag, "label")?;
    let width = clamp_width(number(tag, "width"), DEFAULT_WIDTH, 1024);
    match bare_id(&kind) {
        "text" => {
            let max_length = number(tag, "max_length").map_or(32, |m| m.max(0.0) as usize);
            let initial = string(tag, "initial").unwrap_or_default();
            Some(Input::Text {
                key,
                label,
                width,
                label_visible: boolean(tag, "label_visible").unwrap_or(true),
                initial: initial.chars().take(MAX_TEXT_INPUT).collect(),
                max_length: max_length.min(MAX_TEXT_INPUT),
                multiline_height: tag
                    .get("multiline")
                    .map(|m| clamp_width(number(m, "height"), 9 * 4, 512)),
            })
        }
        "boolean" => Some(Input::Boolean {
            key,
            label,
            initial: boolean(tag, "initial").unwrap_or(false),
            on_true: string(tag, "on_true").unwrap_or_else(|| "true".into()),
            on_false: string(tag, "on_false").unwrap_or_else(|| "false".into()),
        }),
        "single_option" => {
            let mut options = Vec::new();
            let mut initial = 0;
            let Some(Nbt::List(list)) = tag.get("options") else {
                return None;
            };
            for entry in list.iter().take(MAX_OPTIONS) {
                // An option is a compound, or just the id as a string.
                let (id, display, selected) = match entry {
                    Nbt::String(id) => (id.clone(), None, false),
                    other => (
                        string(other, "id")?,
                        text_field(other, "display"),
                        boolean(other, "initial").unwrap_or(false),
                    ),
                };
                if selected {
                    initial = options.len();
                }
                options.push(OptionEntry { id, display });
            }
            if options.is_empty() {
                return None;
            }
            Some(Input::SingleOption {
                key,
                label,
                width,
                label_visible: boolean(tag, "label_visible").unwrap_or(true),
                options,
                initial,
            })
        }
        "number_range" => {
            let start = number(tag, "start")?;
            let end = number(tag, "end")?;
            if !(start.is_finite() && end.is_finite()) || end < start {
                return None;
            }
            let step = number(tag, "step").filter(|s| s.is_finite() && *s > 0.0);
            let initial = number(tag, "initial")
                .filter(|v| v.is_finite())
                .unwrap_or((start + end) / 2.0)
                .clamp(start, end);
            Some(Input::NumberRange {
                key,
                label,
                width,
                start,
                end,
                step,
                initial,
                label_format: string(tag, "label_format")
                    .unwrap_or_else(|| "options.generic_value".into()),
            })
        }
        _ => None,
    }
}

fn columns(tag: &Nbt) -> usize {
    number(tag, "columns").map_or(2, |c| (c as i64).clamp(1, 16) as usize)
}

fn buttons(tag: &Nbt, key: &str) -> Vec<Button> {
    tag.get(key)
        .map(one_or_many)
        .unwrap_or_default()
        .into_iter()
        .take(MAX_BUTTONS)
        .filter_map(parse_button)
        .collect()
}

/// Reads a dialog. `None` when it is not one a screen can show.
pub fn parse(tag: &Nbt) -> Option<Dialog> {
    let kind = string(tag, "type")?;
    let title = text_field(tag, "title")?;
    let exit = tag.get("exit_action").and_then(parse_button);
    let kind = match bare_id(&kind) {
        "notice" => Kind::Notice {
            action: tag
                .get("action")
                .and_then(parse_button)
                .unwrap_or_else(ok_button),
        },
        "confirmation" => Kind::Confirmation {
            yes: parse_button(tag.get("yes")?)?,
            no: parse_button(tag.get("no")?)?,
        },
        "multi_action" => {
            let actions = buttons(tag, "actions");
            if actions.is_empty() {
                return None;
            }
            Kind::MultiAction {
                actions,
                columns: columns(tag),
                exit,
            }
        }
        "server_links" => Kind::ServerLinks {
            columns: columns(tag),
            button_width: clamp_width(number(tag, "button_width"), DEFAULT_BUTTON_WIDTH, 1024),
            exit,
        },
        "dialog_list" => Kind::DialogList {
            dialogs: tag
                .get("dialogs")
                .map(one_or_many)
                .unwrap_or_default()
                .into_iter()
                .filter(|d| matches!(d, Nbt::Compound(_)))
                .take(MAX_BUTTONS)
                .cloned()
                .collect(),
            columns: columns(tag),
            button_width: clamp_width(number(tag, "button_width"), DEFAULT_BUTTON_WIDTH, 1024),
            exit,
        },
        _ => return None,
    };
    let after_action = match string(tag, "after_action").as_deref().map(bare_id) {
        Some("none") => AfterAction::None,
        Some("wait_for_response") => AfterAction::WaitForResponse,
        _ => AfterAction::Close,
    };
    Some(Dialog {
        title,
        external_title: text_field(tag, "external_title"),
        body: tag
            .get("body")
            .map(one_or_many)
            .unwrap_or_default()
            .into_iter()
            .take(MAX_BODY)
            .filter_map(parse_body)
            .collect(),
        inputs: match tag.get("inputs") {
            Some(Nbt::List(list)) => list
                .iter()
                .take(MAX_INPUTS)
                .filter_map(parse_input)
                .collect(),
            _ => Vec::new(),
        },
        can_close_with_escape: boolean(tag, "can_close_with_escape").unwrap_or(true),
        after_action,
        kind,
    })
}

/// One input's current value.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Text(String),
    Bool(bool),
    Option(usize),
    Number(f64),
}

/// The number the way a command or payload shows it: `5` for a whole value.
pub fn number_text(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e9 {
        format!("{}", v as i64)
    } else {
        format!("{}", v as f32)
    }
}

/// The text a value gives a `$(key)` in a template.
pub fn value_text(input: &Input, value: &Value) -> String {
    match (input, value) {
        (_, Value::Text(t)) => t.clone(),
        (
            Input::Boolean {
                on_true, on_false, ..
            },
            Value::Bool(b),
        ) => if *b { on_true } else { on_false }.clone(),
        (_, Value::Bool(b)) => b.to_string(),
        (Input::SingleOption { options, .. }, Value::Option(i)) => {
            options.get(*i).map(|o| o.id.clone()).unwrap_or_default()
        }
        (_, Value::Option(_)) => String::new(),
        (_, Value::Number(n)) => number_text(*n),
    }
}

/// Fills `$(key)` in `template`. `None` when a key has no input or the result
/// would hold a control character (a newline would split one command in two).
pub fn substitute(template: &str, lookup: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("$(") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let end = after.find(')')?;
        out.push_str(&lookup(&after[..end])?);
        rest = &after[end + 1..];
        if out.len() > 32_768 {
            return None;
        }
    }
    out.push_str(rest);
    (!out.chars().any(char::is_control)).then_some(out)
}

/// The payload of a dynamic custom action: the additions, then every input by key.
pub fn custom_payload(additions: Option<&Nbt>, inputs: &[(String, Nbt)]) -> Nbt {
    let mut entries: Vec<(String, Nbt)> = match additions {
        Some(Nbt::Compound(e)) => e.clone(),
        _ => Vec::new(),
    };
    for (key, value) in inputs {
        match entries.iter_mut().find(|(k, _)| k == key) {
            Some((_, old)) => *old = value.clone(),
            None => entries.push((key.clone(), value.clone())),
        }
    }
    Nbt::Compound(entries)
}

/// The step grid of a number range: the nearest allowed value to `v`.
pub fn snap(v: f64, start: f64, end: f64, step: Option<f64>) -> f64 {
    let v = v.clamp(start, end);
    match step {
        Some(step) => (start + ((v - start) / step).round() * step).clamp(start, end),
        None => v,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &str) -> Nbt {
        Nbt::String(v.into())
    }
    fn c(entries: Vec<(&str, Nbt)>) -> Nbt {
        Nbt::Compound(entries.into_iter().map(|(k, v)| (k.into(), v)).collect())
    }

    #[test]
    fn notice_has_a_default_ok_button() {
        let d = parse(&c(vec![
            ("type", s("minecraft:notice")),
            ("title", s("Hi")),
        ]))
        .unwrap();
        assert!(matches!(d.kind, Kind::Notice { .. }));
        assert!(d.can_close_with_escape);
        assert_eq!(d.after_action, AfterAction::Close);
    }

    #[test]
    fn confirmation_needs_both_buttons() {
        let button = c(vec![("label", s("Y"))]);
        let d = c(vec![
            ("type", s("confirmation")),
            ("title", s("t")),
            ("yes", button.clone()),
        ]);
        assert!(parse(&d).is_none());
    }

    #[test]
    fn inputs_and_actions_parse() {
        let tag = c(vec![
            ("type", s("minecraft:multi_action")),
            ("title", s("t")),
            ("after_action", s("none")),
            (
                "inputs",
                Nbt::List(vec![
                    c(vec![
                        ("type", s("minecraft:text")),
                        ("key", s("name")),
                        ("label", s("Name")),
                        ("max_length", Nbt::Int(10)),
                    ]),
                    c(vec![
                        ("type", s("boolean")),
                        ("key", s("bad key")),
                        ("label", s("x")),
                    ]),
                    c(vec![
                        ("type", s("number_range")),
                        ("key", s("n")),
                        ("label", s("N")),
                        ("start", Nbt::Float(0.0)),
                        ("end", Nbt::Float(10.0)),
                        ("step", Nbt::Float(2.0)),
                    ]),
                ]),
            ),
            (
                "actions",
                Nbt::List(vec![c(vec![
                    ("label", s("Go")),
                    (
                        "action",
                        c(vec![
                            ("type", s("minecraft:dynamic/run_command")),
                            ("template", s("say $(name)")),
                        ]),
                    ),
                ])]),
            ),
        ]);
        let d = parse(&tag).unwrap();
        assert_eq!(d.inputs.len(), 2, "the key with a space is dropped");
        assert_eq!(d.after_action, AfterAction::None);
        let Kind::MultiAction {
            actions, columns, ..
        } = &d.kind
        else {
            panic!()
        };
        assert_eq!(*columns, 2);
        assert_eq!(
            actions[0].action,
            Some(Action::DynamicRunCommand("say $(name)".into()))
        );
        match &d.inputs[1] {
            Input::NumberRange { initial, .. } => assert_eq!(*initial, 5.0),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn lists_are_capped() {
        let many = Nbt::List((0..500).map(|_| c(vec![("label", s("b"))])).collect());
        let d = parse(&c(vec![
            ("type", s("multi_action")),
            ("title", s("t")),
            ("actions", many),
        ]))
        .unwrap();
        let Kind::MultiAction { actions, .. } = d.kind else {
            panic!()
        };
        assert_eq!(actions.len(), MAX_BUTTONS);
    }

    #[test]
    fn substitution_fills_keys_and_refuses_control_characters() {
        let look = |k: &str| match k {
            "a" => Some("x".to_string()),
            "nl" => Some("x\ny".to_string()),
            _ => None,
        };
        assert_eq!(
            substitute("say $(a) $(a)!", &look).as_deref(),
            Some("say x x!")
        );
        assert_eq!(substitute("say $(b)", &look), None);
        assert_eq!(substitute("say $(nl)", &look), None);
        assert_eq!(substitute("say $(a", &look), None);
        assert_eq!(substitute("plain", &look).as_deref(), Some("plain"));
    }

    #[test]
    fn numbers_and_steps() {
        assert_eq!(number_text(5.0), "5");
        assert_eq!(number_text(2.5), "2.5");
        assert_eq!(snap(4.9, 0.0, 10.0, Some(2.0)), 4.0);
        assert_eq!(snap(5.1, 0.0, 10.0, Some(2.0)), 6.0);
        assert_eq!(snap(99.0, 0.0, 10.0, None), 10.0);
    }

    #[test]
    fn actions_parse_by_type() {
        let a = parse_action(&c(vec![("type", s("open_url")), ("url", s("https://a.b"))]));
        assert_eq!(a, Some(Action::OpenUrl("https://a.b".into())));
        assert_eq!(parse_action(&c(vec![("type", s("unknown"))])), None);
        let a = parse_action(&c(vec![("type", s("minecraft:custom")), ("id", s("a:b"))]));
        assert_eq!(
            a,
            Some(Action::Custom {
                id: "a:b".into(),
                payload: None
            })
        );
    }
}
