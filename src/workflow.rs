//! Step files: what to do, what to expect, and how to compare that with a page.
//!
//! Nothing here needs a browser, so both versions can share the same test cases.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{Error, Result};
use crate::look::View;
use crate::observation::{Node, NodeState, escape_text};
use crate::observe::tidy;

/// Most steps in one file.
pub const MAX_STEPS: usize = 200;
/// Longest wait that a step may ask for.
const MAX_TIMEOUT_MS: u64 = 600_000;

/// What to act on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "TargetForm")]
pub enum Target {
    /// An identifier from the current view, such as `e11`.
    Id(String),
    /// A role and the complete name.
    Named {
        /// Role, such as `button`.
        role: String,
        /// Complete name.
        name: String,
        /// Text that must be near the item, such as the product in the same row.
        #[serde(rename = "in", skip_serializing_if = "Option::is_none")]
        within: Option<String>,
    },
}

#[derive(Deserialize)]
#[serde(untagged)]
enum TargetForm {
    Short(String),
    Full(NamedForm),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NamedForm {
    role: String,
    name: String,
    #[serde(rename = "in")]
    within: Option<String>,
}

impl TryFrom<TargetForm> for Target {
    type Error = Error;

    fn try_from(form: TargetForm) -> Result<Self> {
        match form {
            TargetForm::Short(text) => Self::parse(&text),
            TargetForm::Full(form) => Ok(Self::Named {
                role: form.role,
                name: tidy(&form.name),
                within: form.within.map(|text| tidy(&text)),
            }),
        }
    }
}

impl Target {
    /// Read `e11`, `f2/e7` or `button:Save`.
    ///
    /// # Errors
    ///
    /// Returns `invalid_target` for anything else.
    pub fn parse(text: &str) -> Result<Self> {
        let text = text.trim();
        let numbered = |text: &str, letter: char| {
            text.strip_prefix(letter).is_some_and(|number| {
                !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
            })
        };
        let is_id = match text.split_once('/') {
            Some((frame, item)) => numbered(frame, 'f') && numbered(item, 'e'),
            None => numbered(text, 'e'),
        };
        if is_id {
            return Ok(Self::Id(text.to_owned()));
        }
        match text.split_once(':') {
            Some((role, name)) if !role.trim().is_empty() => Ok(Self::Named {
                role: role.trim().to_owned(),
                name: tidy(name),
                within: None,
            }),
            _ => Err(Error::browser(
                "invalid_target",
                "use an identifier such as e11, or a role and name such as button:Save",
            )),
        }
    }

    /// Require nearby text, for example to choose between equal buttons.
    ///
    /// # Errors
    ///
    /// Returns `invalid_target` for an identifier, which is already exact.
    pub fn within(self, text: &str) -> Result<Self> {
        match self {
            Self::Named { role, name, .. } => Ok(Self::Named {
                role,
                name,
                within: Some(tidy(text)),
            }),
            Self::Id(_) => Err(Error::browser(
                "invalid_target",
                "'in' works only with a role and name, not with an identifier",
            )),
        }
    }

    /// Short form for messages.
    #[must_use]
    pub fn describe(&self) -> String {
        match self {
            Self::Id(id) => id.clone(),
            Self::Named { role, name, within } => {
                let mut text = format!("{role} \"{}\"", escape_text(name));
                if let Some(within) = within {
                    let _ = write!(text, " in \"{}\"", escape_text(within));
                }
                text
            }
        }
    }
}

/// Something that must be true after an action.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Expect {
    /// Role of the item.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// Complete name of the item.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Part of the name of the item.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contains: Option<String>,
    /// Text near the item.
    #[serde(rename = "in", skip_serializing_if = "Option::is_none")]
    pub within: Option<String>,
    /// Complete value of a field.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// States the item must have.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub states: Vec<NodeState>,
    /// The item must not be there.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub gone: bool,
    /// Text that the page address must contain.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

impl Expect {
    fn names_item(&self) -> bool {
        self.role.is_some() || self.name.is_some() || self.contains.is_some()
    }

    fn check(&self) -> std::result::Result<(), &'static str> {
        let details = self.within.is_some() || self.value.is_some() || !self.states.is_empty();
        if !self.names_item() && self.url.is_none() {
            return Err("an expectation needs role, name, contains or url");
        }
        if !self.names_item() && (self.gone || details) {
            return Err("gone, in, value and states need role, name or contains");
        }
        Ok(())
    }

    /// Whether the page is as expected.
    #[must_use]
    pub fn holds(&self, view: &View) -> bool {
        let address = view.observation.url.as_deref().unwrap_or_default();
        if self
            .url
            .as_ref()
            .is_some_and(|part| !address.contains(part))
        {
            return false;
        }
        !self.names_item() || self.find(view).is_some() != self.gone
    }

    fn find<'a>(&self, view: &'a View) -> Option<&'a Node> {
        view.observation
            .nodes
            .iter()
            .enumerate()
            .find(|(index, node)| {
                let role = self.role.as_ref().is_none_or(|role| *role == node.role);
                let name = self
                    .name
                    .as_ref()
                    .is_none_or(|name| tidy(name) == node.name);
                let part = self
                    .contains
                    .as_ref()
                    .is_none_or(|part| node.name.contains(&tidy(part)));
                let near = self
                    .within
                    .as_ref()
                    .is_none_or(|text| has_words(view.context(*index), text));
                let value = self
                    .value
                    .as_ref()
                    .is_none_or(|value| node.visible_value().unwrap_or_default() == value);
                let states = self.states.iter().all(|state| node.states.contains(state));
                role && name && part && near && value && states
            })
            .map(|(_, node)| node)
    }

    /// Short form for messages.
    #[must_use]
    pub fn describe(&self) -> String {
        let mut text = String::new();
        if self.gone {
            text.push_str("no ");
        }
        if self.names_item() {
            text.push_str(self.role.as_deref().unwrap_or("item"));
        }
        for (label, part) in [
            (" ", &self.name),
            (" containing ", &self.contains),
            (" in ", &self.within),
            (" value=", &self.value),
        ] {
            if let Some(part) = part {
                let _ = write!(text, "{label}\"{}\"", escape_text(part));
            }
        }
        if !self.states.is_empty() {
            let names: Vec<&str> = self.states.iter().map(|state| state.name()).collect();
            let _ = write!(text, " [{}]", names.join(", "));
        }
        if let Some(url) = &self.url {
            let and = if text.is_empty() { "" } else { " and " };
            let _ = write!(text, "{and}address containing \"{}\"", escape_text(url));
        }
        text
    }
}

/// True when `text` contains `wanted` as complete words, so "Pen 1" is not found in "Pen 12".
pub(crate) fn has_words(text: &str, wanted: &str) -> bool {
    !wanted.is_empty()
        && text.match_indices(wanted).any(|(start, found)| {
            let before = text[..start].chars().next_back();
            let after = text[start + found.len()..].chars().next();
            !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
        })
}

/// One action on a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Press the mouse button on an item.
    Click(Target),
    /// Replace the content of a field.
    Fill {
        /// The field.
        target: Target,
        /// The new content.
        value: Input,
    },
    /// Choose from a list.
    Select {
        /// The list.
        target: Target,
        /// Visible text of the choice.
        option: String,
    },
    /// Press a key, such as `Enter` or `Control+A`.
    Press {
        /// Key name.
        key: String,
        /// Item that receives the key. Without it, the page decides.
        on: Option<Target>,
    },
    /// Move the page.
    Scroll(Scroll),
    /// Go to an address.
    Open(String),
}

/// Text to type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    /// Written in the step. May be shown.
    Plain(String),
    /// Name of a variable that holds a secret. The value itself is never shown.
    Secret(String),
}

/// Where to scroll.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scroll {
    /// One screen down.
    Down,
    /// One screen up.
    Up,
    /// Until an item is on the screen.
    To(Target),
}

impl Action {
    /// The item this action needs.
    #[must_use]
    pub fn target(&self) -> Option<&Target> {
        match self {
            Self::Click(target)
            | Self::Fill { target, .. }
            | Self::Select { target, .. }
            | Self::Scroll(Scroll::To(target)) => Some(target),
            Self::Press { on, .. } => on.as_ref(),
            Self::Scroll(_) | Self::Open(_) => None,
        }
    }

    /// Short form for messages. Typed text is left out, because it may be private.
    #[must_use]
    pub fn describe(&self) -> String {
        match self {
            Self::Click(target) => format!("click {}", target.describe()),
            Self::Fill { target, .. } => format!("fill {}", target.describe()),
            Self::Select { target, option } => {
                format!(
                    "select \"{}\" in {}",
                    escape_text(option),
                    target.describe()
                )
            }
            Self::Press { key, on: None } => format!("press {}", escape_text(key)),
            Self::Press { key, on: Some(on) } => {
                format!("press {} on {}", escape_text(key), on.describe())
            }
            Self::Scroll(Scroll::Down) => "scroll down".to_owned(),
            Self::Scroll(Scroll::Up) => "scroll up".to_owned(),
            Self::Scroll(Scroll::To(target)) => format!("scroll to {}", target.describe()),
            Self::Open(url) => format!("open {}", crate::policy::site(url)),
        }
    }
}

/// One checked step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// What to do.
    pub action: Action,
    /// What must be true afterwards.
    pub expect: Vec<Expect>,
    /// Longest wait for the result.
    pub timeout_ms: Option<u64>,
    /// Answer "OK" to a question the page asks with a browser dialog.
    pub accept_dialog: bool,
    /// Steps that run once when this one does not pass.
    pub on_fail: Vec<Step>,
}

/// A step as written in a file. Exactly one action is allowed.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct StepForm {
    click: Option<Target>,
    fill: Option<Target>,
    value: Option<String>,
    value_env: Option<String>,
    select: Option<Target>,
    option: Option<String>,
    press: Option<String>,
    on: Option<Target>,
    scroll: Option<Value>,
    open: Option<String>,
    #[serde(rename = "in")]
    within: Option<String>,
    expect: Option<Value>,
    timeout_ms: Option<u64>,
    accept_dialog: bool,
    on_fail: Vec<Value>,
}

/// Read and check a complete list of steps.
///
/// # Errors
///
/// Returns `invalid_steps` with the number of the first wrong step. The message never repeats
/// values from the file, because they may be secret.
pub fn parse_steps(steps: &Value) -> Result<Vec<Step>> {
    let Some(list) = steps.as_array() else {
        return Err(Error::browser("invalid_steps", "expected a list of steps"));
    };
    if list.is_empty() || list.len() > MAX_STEPS {
        return Err(Error::browser(
            "invalid_steps",
            format!("expected 1 to {MAX_STEPS} steps, found {}", list.len()),
        ));
    }
    list.iter()
        .enumerate()
        .map(|(index, step)| parse_step(step, true).map_err(|problem| at_step(index + 1, &problem)))
        .collect()
}

fn at_step(number: usize, problem: &str) -> Error {
    Error::browser("invalid_steps", format!("step {number}: {problem}"))
}

fn parse_step(step: &Value, may_recover: bool) -> std::result::Result<Step, String> {
    let form: StepForm = serde_json::from_value(step.clone()).map_err(|error| explain(&error))?;
    let named = |target: Target| match &form.within {
        Some(text) => target.within(text).map_err(|error| error.to_string()),
        None => Ok(target),
    };

    let mut actions = Vec::new();
    if let Some(target) = form.click {
        actions.push(Action::Click(named(target)?));
    }
    if let Some(target) = form.fill {
        let value = match (&form.value, &form.value_env) {
            (Some(value), None) => Input::Plain(value.clone()),
            (None, Some(name)) => Input::Secret(name.clone()),
            _ => return Err("fill needs either value or value_env".to_owned()),
        };
        actions.push(Action::Fill {
            target: named(target)?,
            value,
        });
    } else if form.value.is_some() || form.value_env.is_some() {
        return Err("value and value_env belong to fill".to_owned());
    }
    if let Some(target) = form.select {
        let Some(option) = form.option.clone() else {
            return Err("select needs option".to_owned());
        };
        actions.push(Action::Select {
            target: named(target)?,
            option: tidy(&option),
        });
    } else if form.option.is_some() {
        return Err("option belongs to select".to_owned());
    }
    if let Some(key) = form.press {
        let on = form.on.map(named).transpose()?;
        actions.push(Action::Press { key, on });
    } else if form.on.is_some() {
        return Err("on belongs to press".to_owned());
    }
    if let Some(to) = form.scroll {
        actions.push(Action::Scroll(match to.as_str() {
            Some("down") => Scroll::Down,
            Some("up") => Scroll::Up,
            _ => {
                let target = serde_json::from_value(to)
                    .map_err(|_| "scroll needs down, up or an item".to_owned())?;
                Scroll::To(named(target)?)
            }
        }));
    }
    if let Some(url) = form.open {
        actions.push(Action::Open(url));
    }
    let action = match <[Action; 1]>::try_from(actions) {
        Ok([action]) => action,
        Err(_) => {
            return Err(
                "expected exactly one of click, fill, select, press, scroll or open".to_owned(),
            );
        }
    };
    if form.within.is_some() && action.target().is_none() {
        return Err("'in' needs an item".to_owned());
    }

    let expect: Vec<Expect> = match form.expect {
        None => Ok(Vec::new()),
        Some(Value::Array(all)) => serde_json::from_value(Value::Array(all)),
        Some(one) => serde_json::from_value(one).map(|one| vec![one]),
    }
    .map_err(|error| format!("expect: {}", explain(&error)))?;
    for one in &expect {
        one.check()?;
    }
    if form
        .timeout_ms
        .is_some_and(|time| time == 0 || time > MAX_TIMEOUT_MS)
    {
        return Err(format!("timeout_ms must be 1 to {MAX_TIMEOUT_MS}"));
    }
    if !may_recover && !form.on_fail.is_empty() {
        return Err("on_fail may not contain another on_fail".to_owned());
    }
    let on_fail = form
        .on_fail
        .iter()
        .map(|step| parse_step(step, false).map_err(|problem| format!("on_fail: {problem}")))
        .collect::<std::result::Result<_, _>>()?;
    Ok(Step {
        action,
        expect,
        timeout_ms: form.timeout_ms,
        accept_dialog: form.accept_dialog,
        on_fail,
    })
}

/// Explain a format problem without repeating values from the file.
fn explain(error: &serde_json::Error) -> String {
    let text = error.to_string();
    let safe = [
        "unknown field",
        "missing field",
        "use an identifier",
        "unknown variant",
    ]
    .iter()
    .any(|start| text.starts_with(start));
    if safe {
        text
    } else {
        "a field has the wrong type".to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn targets_have_one_meaning() {
        assert_eq!(Target::parse("e11").unwrap(), Target::Id("e11".to_owned()));
        assert_eq!(
            Target::parse("f2/e7").unwrap(),
            Target::Id("f2/e7".to_owned())
        );
        let Target::Named { role, name, .. } = Target::parse("button: Time: 10:30 ").unwrap()
        else {
            panic!("expected a name");
        };
        assert_eq!((role.as_str(), name.as_str()), ("button", "Time: 10:30"));
        for bad in ["", "Save", ":Save", "e1x", "f1"] {
            assert_eq!(Target::parse(bad).unwrap_err().code(), "invalid_target");
        }
    }

    #[test]
    fn a_complete_file_is_read() {
        let steps = parse_steps(&json!([
            {"click": "button:Add", "in": "Pen 2", "expect": {"name": "Cart (1)"}},
            {"fill": {"role": "textbox", "name": "PIN"}, "value_env": "PIN", "timeout_ms": 500},
            {"press": "Enter", "expect": [{"url": "/done"}, {"role": "dialog", "gone": true}],
             "on_fail": [{"click": "button:Close"}]},
            {"scroll": "down"}, {"scroll": "e5"}, {"select": "e2", "option": "Hawassa"}
        ]))
        .unwrap();
        assert_eq!(steps.len(), 6);
        assert_eq!(
            steps[0].action.describe(),
            "click button \"Add\" in \"Pen 2\""
        );
        assert_eq!(steps[2].expect[1].describe(), "no dialog");
        assert_eq!(steps[2].on_fail.len(), 1);
    }

    #[test]
    fn mistakes_are_found_before_anything_runs() {
        for (bad, hint) in [
            (json!([]), "1 to 200"),
            (json!({"click": "e1"}), "list"),
            (json!([{"clik": "e1"}]), "clik"),
            (json!([{"click": "e1", "press": "Enter"}]), "exactly one"),
            (json!([{"click": "e1"}, {}]), "step 2"),
            (json!([{"fill": "e1"}]), "value"),
            (json!([{"click": "e1", "value": "x"}]), "belong"),
            (json!([{"click": "e1", "expect": {}}]), "needs role"),
            (
                json!([{"click": "e1", "expect": {"url": "x", "gone": true}}]),
                "gone",
            ),
            (json!([{"click": "e1", "in": "Pen"}]), "'in'"),
            (json!([{"click": "e1", "timeout_ms": 0}]), "timeout_ms"),
            (
                json!([{"click": "e1", "on_fail": [{"click": "e2", "on_fail": [{"click": "e3"}]}]}]),
                "another on_fail",
            ),
        ] {
            let problem = parse_steps(&bad).unwrap_err();
            assert_eq!(problem.code(), "invalid_steps");
            assert!(problem.to_string().contains(hint), "{bad}: {problem}");
        }
        let secret = json!([{"fill": "e1", "value": 12345}]);
        assert!(
            !parse_steps(&secret)
                .unwrap_err()
                .to_string()
                .contains("12345")
        );
    }

    #[test]
    fn nearby_text_matches_whole_words() {
        assert!(has_words("Pen 1 50 birr Add", "Pen 1"));
        assert!(!has_words("Pen 12 50 birr Add", "Pen 1"));
        assert!(!has_words("Pen", ""));
    }
}
