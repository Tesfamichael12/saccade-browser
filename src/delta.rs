//! Delta reports between page observations.
//!
//! A delta compares a baseline observation and a current observation by document-scoped element
//! identifier. It can optionally use an earlier observation as history so elements that reappear
//! are reported as restored rather than new.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::observation::{Node, Observation};

/// A node that changed between two observations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangedNode {
    /// Element identifier shared by both versions.
    pub id: String,
    /// Node before the change.
    pub before: Node,
    /// Node after the change.
    pub after: Node,
}

/// Changes between two observations of the same document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Delta {
    /// Document identifier of the baseline observation.
    pub baseline_document: String,
    /// Document identifier of the current observation.
    pub current_document: String,
    /// Nodes present only in the current observation.
    pub added: Vec<Node>,
    /// Nodes present in both observations with at least one changed field.
    pub changed: Vec<ChangedNode>,
    /// Nodes present only in the baseline observation.
    pub removed: Vec<Node>,
    /// Nodes that were present earlier, absent from the baseline, and present again now.
    pub restored: Vec<Node>,
    /// Number of nodes that exist in both observations with identical fields.
    pub unchanged: usize,
}

impl Delta {
    /// True when there are no added, changed, removed or restored nodes.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.added.is_empty()
            && self.changed.is_empty()
            && self.removed.is_empty()
            && self.restored.is_empty()
    }

    /// Render a compact human-readable delta.
    ///
    /// The format is intentionally simple: `+` added, `~` changed, `-` removed and `^` restored.
    #[must_use]
    pub fn render_text(&self) -> String {
        let mut lines = Vec::new();

        for node in &self.added {
            lines.push(format!("+ {}", node.render_line()));
        }
        for change in &self.changed {
            lines.push(format!(
                "~ {} -> {}",
                change.before.render_line(),
                change.after.render_line()
            ));
        }
        for node in &self.removed {
            lines.push(format!("- {}", node.render_line()));
        }
        for node in &self.restored {
            lines.push(format!("^ {}", node.render_line()));
        }

        if lines.is_empty() {
            format!("ok: no changes ({} nodes unchanged)", self.unchanged)
        } else {
            lines.join("\n")
        }
    }
}

/// Compare two observations without observation history.
///
/// # Errors
///
/// Returns an error if either observation fails validation.
pub fn diff(baseline: &Observation, current: &Observation) -> Result<Delta> {
    diff_with_optional_history(baseline, current, None)
}

/// Compare two observations, using an earlier observation to detect restored nodes.
///
/// # Errors
///
/// Returns an error if any observation fails validation.
pub fn diff_with_history(
    earlier: &Observation,
    baseline: &Observation,
    current: &Observation,
) -> Result<Delta> {
    earlier.validate()?;
    diff_with_optional_history(baseline, current, Some(earlier))
}

fn diff_with_optional_history(
    baseline: &Observation,
    current: &Observation,
    earlier: Option<&Observation>,
) -> Result<Delta> {
    baseline.validate()?;
    current.validate()?;

    if baseline.document != current.document {
        return Ok(Delta {
            baseline_document: baseline.document.clone(),
            current_document: current.document.clone(),
            added: current.nodes.clone(),
            changed: Vec::new(),
            removed: baseline.nodes.clone(),
            restored: Vec::new(),
            unchanged: 0,
        });
    }

    let baseline_by_id: HashMap<&str, &Node> = baseline
        .nodes
        .iter()
        .map(|node| (node.id.as_str(), node))
        .collect();
    let current_ids: HashSet<&str> = current.nodes.iter().map(|node| node.id.as_str()).collect();
    let history_by_id: Option<HashMap<&str, &Node>> = earlier
        .filter(|observation| observation.document == current.document)
        .map(|observation| {
            observation
                .nodes
                .iter()
                .map(|node| (node.id.as_str(), node))
                .collect()
        });

    let mut added = Vec::new();
    let mut changed = Vec::new();
    let mut restored = Vec::new();
    let mut unchanged = 0;

    for node in &current.nodes {
        if let Some(before) = baseline_by_id.get(node.id.as_str()) {
            if *before == node {
                unchanged += 1;
            } else {
                changed.push(ChangedNode {
                    id: node.id.clone(),
                    before: (*before).clone(),
                    after: node.clone(),
                });
            }
        } else if history_by_id
            .as_ref()
            .is_some_and(|history| history.contains_key(node.id.as_str()))
        {
            restored.push(node.clone());
        } else {
            added.push(node.clone());
        }
    }

    let removed = baseline
        .nodes
        .iter()
        .filter(|node| !current_ids.contains(node.id.as_str()))
        .cloned()
        .collect();

    Ok(Delta {
        baseline_document: baseline.document.clone(),
        current_document: current.document.clone(),
        added,
        changed,
        removed,
        restored,
        unchanged,
    })
}

#[cfg(test)]
mod tests {
    use super::{diff, diff_with_history};
    use crate::observation::{Node, Observation};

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

    fn observation(nodes: Vec<Node>) -> Observation {
        Observation {
            document: "d1".to_owned(),
            mode: Default::default(),
            url: None,
            title: None,
            nodes,
        }
    }

    #[test]
    fn reports_added_changed_and_removed() {
        let before = observation(vec![
            node("e1", "heading", "Shop"),
            node("e2", "button", "Cart (0)"),
            node("e3", "text", "Old"),
        ]);
        let after = observation(vec![
            node("e1", "heading", "Shop"),
            node("e2", "button", "Cart (1)"),
            node("e4", "text", "New"),
        ]);

        let delta = diff(&before, &after).unwrap();
        assert_eq!(delta.unchanged, 1);
        assert_eq!(delta.changed.len(), 1);
        assert_eq!(delta.changed[0].id, "e2");
        assert_eq!(delta.added.len(), 1);
        assert_eq!(delta.added[0].id, "e4");
        assert_eq!(delta.removed.len(), 1);
        assert_eq!(delta.removed[0].id, "e3");
        assert!(delta.restored.is_empty());
    }

    #[test]
    fn detects_restored_nodes_with_history() {
        let earlier = observation(vec![node("e1", "text", "Temporary notice")]);
        let baseline = observation(vec![node("e2", "text", "Body")]);
        let current = observation(vec![
            node("e1", "text", "Temporary notice"),
            node("e2", "text", "Body"),
        ]);

        let delta = diff_with_history(&earlier, &baseline, &current).unwrap();
        assert_eq!(delta.restored.len(), 1);
        assert_eq!(delta.restored[0].id, "e1");
        assert!(delta.added.is_empty());
    }

    #[test]
    fn document_change_is_a_full_replacement() {
        let before = observation(vec![node("e1", "text", "Old page")]);
        let mut after = observation(vec![node("e1", "text", "New page")]);
        after.document = "d2".to_owned();

        let delta = diff(&before, &after).unwrap();
        assert_eq!(delta.added.len(), 1);
        assert_eq!(delta.removed.len(), 1);
        assert!(delta.changed.is_empty());
    }

    #[test]
    fn renders_markers_and_no_change_message() {
        let before = observation(vec![node("e1", "text", "Same")]);
        let unchanged = diff(&before, &before).unwrap();
        assert!(unchanged.is_empty());
        assert!(unchanged.render_text().contains("no changes"));

        let after = observation(vec![node("e1", "text", "Different")]);
        let changed = diff(&before, &after).unwrap();
        assert!(changed.render_text().starts_with('~'));
    }
}
