//! Browser observation model and validation.

use std::collections::HashSet;
use std::fmt;

use serde::{Deserialize, Serialize, Serializer};

use crate::error::{Error, Result};

/// How a page observation was produced.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ObservationMode {
    /// Interactive elements from the accessibility tree (the default).
    #[default]
    AxInteractive,
    /// The full accessibility tree.
    AxFull,
    /// Visible text extracted from the page.
    Text,
    /// A screenshot, represented to the agent as an image reference.
    Screenshot,
    /// HTML or layout-aware markup.
    Html,
    /// Only what changed since the previous observation.
    Diff,
}

/// Ordering priority used when an observation must fit a token budget.
///
/// Variants are declared from most to least important, which also defines the derived `Ord`
/// order used by the ranking engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NodePriority {
    /// Dialogs, alerts and status messages.
    Dialog,
    /// Buttons, links and form fields.
    Control,
    /// Headings and labels that explain the page.
    Heading,
    /// All other text.
    Text,
}

/// A state of an element that matters when deciding what to do with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "kebab-case")]
pub enum NodeState {
    /// A ticked checkbox, chosen radio button or switch that is on.
    Checked,
    /// A checkbox that is neither on nor off.
    Mixed,
    /// A toggle button that is on.
    Pressed,
    /// A chosen option, tab or row.
    Selected,
    /// A menu or section that is open.
    Expanded,
    /// A menu or section that is closed.
    Collapsed,
    /// The element cannot be used now.
    Disabled,
    /// The value can be read but not changed.
    Readonly,
    /// The form cannot be sent without this field.
    Required,
    /// The page rejected the current value.
    Invalid,
}

impl NodeState {
    /// Name used in views and JSON.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Checked => "checked",
            Self::Mixed => "mixed",
            Self::Pressed => "pressed",
            Self::Selected => "selected",
            Self::Expanded => "expanded",
            Self::Collapsed => "collapsed",
            Self::Disabled => "disabled",
            Self::Readonly => "readonly",
            Self::Required => "required",
            Self::Invalid => "invalid",
        }
    }
}

/// Text shown in place of a sensitive value in every output format.
pub const REDACTED: &str = "[redacted]";

/// One element or text item in an observation.
///
/// Serializing or debug-printing a node never reveals a `sensitive` value. Output code therefore
/// cannot leak a secret by forgetting to redact it. Reading a serialized sensitive node back gives
/// the placeholder, not the original value.
#[derive(Clone, PartialEq, Eq, Deserialize)]
pub struct Node {
    /// Document-scoped element identifier, such as `e12` or `d1/f2/e7`.
    pub id: String,
    /// Accessibility role or element kind, such as `button`, `heading` or `text`.
    pub role: String,
    /// Accessible name or visible text.
    #[serde(default)]
    pub name: String,
    /// Current value of a form field or other value-bearing element.
    #[serde(default)]
    pub value: Option<String>,
    /// Whether the agent can act on this element.
    #[serde(default)]
    pub interactive: bool,
    /// Optional explicit priority. When absent, the priority is inferred from the role.
    #[serde(default)]
    pub priority: Option<NodePriority>,
    /// Whether the value is sensitive and must never be rendered in plain text.
    #[serde(default)]
    pub sensitive: bool,
    /// States such as `checked` or `disabled`.
    #[serde(default)]
    pub states: Vec<NodeState>,
    /// Nearby text that tells equal controls apart, such as the product next to an "Add" button.
    #[serde(default)]
    pub context: Option<String>,
}

impl Node {
    /// Return the explicit priority or infer one from the role and interactivity.
    #[must_use]
    pub fn effective_priority(&self) -> NodePriority {
        if let Some(priority) = self.priority {
            return priority;
        }

        match self.role.to_ascii_lowercase().as_str() {
            "alert" | "dialog" | "alertdialog" | "status" => NodePriority::Dialog,
            "heading" => NodePriority::Heading,
            _ if self.interactive => NodePriority::Control,
            _ => NodePriority::Text,
        }
    }

    /// Render one compact, deterministic line for inclusion in a page view.
    #[must_use]
    pub fn render_line(&self) -> String {
        let mut line = format!("{} {} \"{}\"", self.id, self.role, escape_text(&self.name));

        if let Some(value) = self.visible_value() {
            line.push_str(&format!(" value=\"{}\"", escape_text(value)));
        }
        if let Some(context) = &self.context {
            line.push_str(&format!(" in \"{}\"", escape_text(context)));
        }
        self.push_states(&mut line);

        line
    }

    fn push_states(&self, line: &mut String) {
        if !self.states.is_empty() {
            let names: Vec<&str> = self.states.iter().map(|state| state.name()).collect();
            line.push_str(&format!(" [{}]", names.join(", ")));
        }
    }

    /// The value that may be shown to a caller: the placeholder when the node is sensitive.
    #[must_use]
    pub fn visible_value(&self) -> Option<&str> {
        self.value
            .as_deref()
            .map(|value| if self.sensitive { REDACTED } else { value })
    }

    /// Number of characters of name, visible value and context that [`Node::render_shortened`] can keep.
    #[must_use]
    pub fn text_chars(&self) -> usize {
        self.name.chars().count()
            + self
                .visible_value()
                .map_or(0, |value| value.chars().count())
            + self
                .context
                .as_ref()
                .map_or(0, |context| context.chars().count())
    }

    /// Render the node keeping only the first `keep` characters of its name, value and context.
    ///
    /// The identifier and role are always kept. The cut marker is outside the quotes, so page text
    /// cannot imitate it.
    #[must_use]
    pub fn render_shortened(&self, keep: usize) -> String {
        let hidden = self.text_chars().saturating_sub(keep);
        if hidden == 0 {
            return self.render_line();
        }

        let mut keep = keep;
        let mut take = |text: &str| {
            let taken: String = text.chars().take(keep).collect();
            keep -= taken.chars().count();
            taken
        };
        let name = take(&self.name);
        let mut line = format!("{} {} \"{}\"", self.id, self.role, escape_text(&name));
        if let Some(value) = self.visible_value() {
            let value = take(value);
            if !value.is_empty() {
                line.push_str(&format!(" value=\"{}\"", escape_text(&value)));
            }
        }
        if let Some(context) = &self.context {
            let context = take(context);
            if !context.is_empty() {
                line.push_str(&format!(" in \"{}\"", escape_text(&context)));
            }
        }
        self.push_states(&mut line);
        line.push_str(&format!(" [cut: {hidden} characters hidden]"));
        line
    }
}

impl Serialize for Node {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct SafeNode<'a> {
            id: &'a str,
            role: &'a str,
            #[serde(skip_serializing_if = "str::is_empty")]
            name: &'a str,
            #[serde(skip_serializing_if = "Option::is_none")]
            value: Option<&'a str>,
            #[serde(skip_serializing_if = "is_false")]
            interactive: bool,
            #[serde(skip_serializing_if = "Option::is_none")]
            priority: Option<NodePriority>,
            #[serde(skip_serializing_if = "is_false")]
            sensitive: bool,
            #[serde(skip_serializing_if = "<[NodeState]>::is_empty")]
            states: &'a [NodeState],
            #[serde(skip_serializing_if = "Option::is_none")]
            context: Option<&'a str>,
        }

        SafeNode {
            id: &self.id,
            role: &self.role,
            name: &self.name,
            value: self.visible_value(),
            interactive: self.interactive,
            priority: self.priority,
            sensitive: self.sensitive,
            states: &self.states,
            context: self.context.as_deref(),
        }
        .serialize(serializer)
    }
}

impl fmt::Debug for Node {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Node")
            .field("id", &self.id)
            .field("role", &self.role)
            .field("name", &self.name)
            .field("value", &self.visible_value())
            .field("interactive", &self.interactive)
            .field("priority", &self.priority)
            .field("sensitive", &self.sensitive)
            .field("states", &self.states)
            .field("context", &self.context)
            .finish()
    }
}

/// A page observation produced by a browser backend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Observation {
    /// Document epoch identifier. Element identifiers are scoped to this document.
    pub document: String,
    /// Representation that produced this observation.
    #[serde(default)]
    pub mode: ObservationMode,
    /// Final page URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Page title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Elements and text items in document order.
    #[serde(default)]
    pub nodes: Vec<Node>,
}

impl Observation {
    /// Validate identifiers, roles and uniqueness invariants.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidObservation`] when the document identifier is empty, an element
    /// identifier is malformed, a role is empty, or two nodes share an identifier.
    pub fn validate(&self) -> Result<()> {
        if self.document.trim().is_empty() {
            return Err(Error::InvalidObservation(
                "document identifier must not be empty".to_owned(),
            ));
        }
        if !is_valid_identifier(&self.document) {
            return Err(Error::InvalidObservation(format!(
                "document identifier '{}' contains unsupported characters",
                self.document
            )));
        }

        let mut seen = HashSet::with_capacity(self.nodes.len());
        for (index, node) in self.nodes.iter().enumerate() {
            if node.id.is_empty() {
                return Err(Error::InvalidObservation(format!(
                    "node at index {index} has an empty identifier"
                )));
            }
            if !is_valid_identifier(&node.id) {
                return Err(Error::InvalidObservation(format!(
                    "node identifier '{}' at index {index} contains unsupported characters",
                    node.id
                )));
            }
            if node.role.trim().is_empty() {
                return Err(Error::InvalidObservation(format!(
                    "node '{}' at index {index} has an empty role",
                    node.id
                )));
            }
            if !seen.insert(node.id.as_str()) {
                return Err(Error::InvalidObservation(format!(
                    "duplicate node identifier '{}' at index {index}",
                    node.id
                )));
            }
        }

        Ok(())
    }
}

fn is_valid_identifier(identifier: &str) -> bool {
    !identifier.is_empty()
        && identifier.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, ':' | '/' | '_' | '-' | '.')
        })
}

fn is_false(value: &bool) -> bool {
    !*value
}

pub(crate) fn escape_text(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    for character in input.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' | '\r' | '\t' => output.push(' '),
            character if character.is_control() => {}
            character => output.push(character),
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::{Node, NodePriority, Observation};

    fn node(id: &str, role: &str, name: &str) -> Node {
        Node {
            id: id.to_owned(),
            role: role.to_owned(),
            name: name.to_owned(),
            value: None,
            interactive: false,
            priority: None,
            sensitive: false,
            states: Vec::new(),
            context: None,
        }
    }

    #[test]
    fn infers_priority_from_role_and_interactivity() {
        assert_eq!(
            node("e1", "dialog", "Confirm").effective_priority(),
            NodePriority::Dialog
        );
        assert_eq!(
            node("e2", "heading", "Title").effective_priority(),
            NodePriority::Heading
        );
        assert_eq!(
            node("e3", "text", "Hello").effective_priority(),
            NodePriority::Text
        );

        let mut button = node("e4", "button", "Buy");
        button.interactive = true;
        assert_eq!(button.effective_priority(), NodePriority::Control);
    }

    #[test]
    fn explicit_priority_overrides_inference() {
        let mut heading = node("e1", "heading", "Title");
        heading.priority = Some(NodePriority::Dialog);
        assert_eq!(heading.effective_priority(), NodePriority::Dialog);
    }

    #[test]
    fn renders_and_redacts_values() {
        let mut field = node("e5", "textbox", "Password");
        field.value = Some("hunter2".to_owned());
        assert!(field.render_line().contains("value=\"hunter2\""));

        field.sensitive = true;
        let line = field.render_line();
        assert!(line.contains("value=\"[redacted]\""));
        assert!(!line.contains("hunter2"));
    }

    #[test]
    fn sensitive_value_never_leaves_through_json_or_debug() {
        let mut field = node("e5", "textbox", "Password");
        field.value = Some("hunter2".to_owned());
        field.sensitive = true;

        let json = serde_json::to_string(&field).unwrap();
        let debug = format!("{field:?}");
        for output in [&json, &debug, &field.render_shortened(3)] {
            assert!(!output.contains("hunter2"), "leaked in: {output}");
        }
        assert!(json.contains("[redacted]"));
    }

    #[test]
    fn ordinary_nodes_still_round_trip_through_json() {
        let mut field = node("e5", "textbox", "Email");
        field.value = Some("a@example.test".to_owned());
        field.interactive = true;
        let json = serde_json::to_string(&field).unwrap();
        assert_eq!(serde_json::from_str::<Node>(&json).unwrap(), field);
    }

    #[test]
    fn shortened_line_keeps_the_reference_and_counts_hidden_text() {
        let mut field = node("e7", "textbox", "Notes");
        field.value = Some("abcdef".to_owned());
        assert_eq!(field.render_shortened(11), field.render_line());
        assert_eq!(
            field.render_shortened(7),
            "e7 textbox \"Notes\" value=\"ab\" [cut: 4 characters hidden]"
        );
        assert_eq!(
            field.render_shortened(0),
            "e7 textbox \"\" [cut: 11 characters hidden]"
        );
    }

    #[test]
    fn rejects_duplicate_ids() {
        let observation = Observation {
            document: "d1".to_owned(),
            mode: Default::default(),
            url: None,
            title: None,
            nodes: vec![node("e1", "text", "a"), node("e1", "text", "b")],
        };
        assert!(observation.validate().is_err());
    }

    #[test]
    fn accepts_valid_observation() {
        let observation = Observation {
            document: "d1".to_owned(),
            mode: Default::default(),
            url: None,
            title: None,
            nodes: vec![node("e1", "text", "a"), node("d1/f2/e2", "button", "b")],
        };
        assert!(observation.validate().is_ok());
    }
}
