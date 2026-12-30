//! Browser observation model and validation.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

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

/// One element or text item in an observation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Node {
    /// Document-scoped element identifier, such as `e12` or `d1/f2/e7`.
    pub id: String,
    /// Accessibility role or element kind, such as `button`, `heading` or `text`.
    pub role: String,
    /// Accessible name or visible text.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// Current value of a form field or other value-bearing element.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// Whether the agent can act on this element.
    #[serde(default, skip_serializing_if = "is_false")]
    pub interactive: bool,
    /// Optional explicit priority. When absent, the priority is inferred from the role.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<NodePriority>,
    /// Whether the value is sensitive and must never be rendered in plain text.
    #[serde(default, skip_serializing_if = "is_false")]
    pub sensitive: bool,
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

        if let Some(value) = &self.value {
            if self.sensitive {
                line.push_str(" value=\"[redacted]\"");
            } else {
                line.push_str(&format!(" value=\"{}\"", escape_text(value)));
            }
        }

        line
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

fn escape_text(input: &str) -> String {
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
