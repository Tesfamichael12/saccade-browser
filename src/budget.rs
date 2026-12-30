//! Budgeted observation: priority ranking, explicit completeness and continuation cursors.
//!
//! The budget is applied as a hard limit on the estimated token count of the rendered
//! `.content` string. The result always states whether it is complete and how many items were
//! omitted. A caller continues with `next_cursor`, which is an offset into the stable ranked
//! order.

use serde::{Deserialize, Serialize};

use crate::PROTOCOL_VERSION;
use crate::error::{Error, Result};
use crate::observation::{Node, NodePriority, Observation, ObservationMode};
use crate::tokens::{ApproxTokenCounter, TokenCounter};

/// Options controlling how an observation is fitted to a token budget.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BudgetOptions {
    /// Hard upper bound for estimated tokens in the rendered content.
    pub max_tokens: usize,
    /// Optional goal used to rank matching nodes ahead of other nodes at the same priority.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal: Option<String>,
    /// Offset into the ranked order used to continue a previous partial observation.
    #[serde(default)]
    pub cursor: usize,
}

impl BudgetOptions {
    /// Create budget options with a token limit.
    #[must_use]
    pub fn new(max_tokens: usize) -> Self {
        Self {
            max_tokens,
            goal: None,
            cursor: 0,
        }
    }

    /// Set the task goal used for ranking.
    #[must_use]
    pub fn with_goal(mut self, goal: impl Into<String>) -> Self {
        self.goal = Some(goal.into());
        self
    }

    /// Set a continuation cursor.
    #[must_use]
    pub fn with_cursor(mut self, cursor: usize) -> Self {
        self.cursor = cursor;
        self
    }
}

/// Token accounting for a budgeted observation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BudgetStats {
    /// Requested hard limit.
    pub max_tokens: usize,
    /// Estimated tokens in the rendered content.
    pub estimated_tokens: usize,
    /// Identifier of the token counter used for the estimate.
    pub token_estimator: String,
}

/// Counts describing what the budget included and omitted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservationStats {
    /// Total nodes in the original observation.
    pub nodes_total: usize,
    /// Nodes included in this page of the response.
    pub nodes_included: usize,
    /// Nodes omitted after this page in the ranked order.
    pub nodes_omitted: usize,
    /// Total interactive nodes in the original observation.
    pub interactive_total: usize,
    /// Interactive nodes included in this page.
    pub interactive_included: usize,
    /// Interactive nodes omitted after this page.
    pub interactive_omitted: usize,
}

/// Result of fitting an observation into a token budget.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BudgetedObservation {
    /// Protocol version.
    pub protocol: String,
    /// Document epoch the identifiers belong to.
    pub document: String,
    /// Page URL, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Page title, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Observation representation.
    pub mode: ObservationMode,
    /// Goal used for ranking, when supplied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal: Option<String>,
    /// True when no nodes remain after this page.
    pub complete: bool,
    /// Token accounting for this response.
    pub budget: BudgetStats,
    /// Node and reference accounting.
    pub stats: ObservationStats,
    /// Rendered compact view, never exceeding the token budget when non-empty.
    pub content: String,
    /// Offset to pass as `cursor` to retrieve the next page, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<usize>,
}

/// Fit an observation into a token budget.
///
/// Nodes are ranked by priority (dialogs, controls, headings, text), then by goal match, then by
/// original document order. The result is rendered in document order. A continuation cursor is
/// returned whenever nodes remain, and `complete` is only true when nothing was omitted.
///
/// # Errors
///
/// Returns an error if the observation is invalid, `max_tokens` is zero, or the cursor is larger
/// than the number of ranked nodes.
pub fn budget(
    observation: &Observation,
    options: &BudgetOptions,
    counter: &dyn TokenCounter,
) -> Result<BudgetedObservation> {
    observation.validate()?;

    if options.max_tokens == 0 {
        return Err(Error::InvalidBudget(
            "max_tokens must be greater than zero".to_owned(),
        ));
    }

    let ranked = rank_nodes(observation, options.goal.as_deref());
    let total_ranked = ranked.len();
    if options.cursor > total_ranked {
        return Err(Error::CursorOutOfRange {
            cursor: options.cursor,
            total: total_ranked,
        });
    }

    let mut selected: Vec<usize> = Vec::new();
    for candidate in ranked.iter().skip(options.cursor) {
        selected.push(candidate.index);
        let omitted = total_ranked - (options.cursor + selected.len());
        let content = render_content(observation, &selected, omitted);
        if counter.count(&content) > options.max_tokens {
            selected.pop();
            break;
        }
    }

    let omitted = total_ranked - (options.cursor + selected.len());
    let mut content = render_content(observation, &selected, omitted);
    if counter.count(&content) > options.max_tokens {
        // Only possible when nothing was selected and even the omission marker cannot fit.
        content.clear();
    }

    let included_ranked = selected.len();
    let interactive_included = selected
        .iter()
        .filter(|&&index| observation.nodes[index].interactive)
        .count();
    let interactive_omitted = ranked
        .iter()
        .skip(options.cursor + included_ranked)
        .filter(|candidate| observation.nodes[candidate.index].interactive)
        .count();

    let complete = omitted == 0;
    let next_cursor = if complete {
        None
    } else {
        Some(options.cursor + included_ranked)
    };

    Ok(BudgetedObservation {
        protocol: PROTOCOL_VERSION.to_owned(),
        document: observation.document.clone(),
        url: observation.url.clone(),
        title: observation.title.clone(),
        mode: observation.mode,
        goal: options.goal.clone(),
        complete,
        budget: BudgetStats {
            max_tokens: options.max_tokens,
            estimated_tokens: counter.count(&content),
            token_estimator: counter.name().to_owned(),
        },
        stats: ObservationStats {
            nodes_total: observation.nodes.len(),
            nodes_included: selected.len(),
            nodes_omitted: omitted,
            interactive_total: observation
                .nodes
                .iter()
                .filter(|node| node.interactive)
                .count(),
            interactive_included,
            interactive_omitted,
        },
        content,
        next_cursor,
    })
}

#[derive(Debug, Clone)]
struct RankedNode {
    index: usize,
    priority: NodePriority,
    goal_match: bool,
}

fn rank_nodes(observation: &Observation, goal: Option<&str>) -> Vec<RankedNode> {
    let mut ranked: Vec<RankedNode> = observation
        .nodes
        .iter()
        .enumerate()
        .map(|(index, node)| RankedNode {
            index,
            priority: node.effective_priority(),
            goal_match: goal_matches(node, goal),
        })
        .collect();

    ranked.sort_by_key(|candidate| (candidate.priority, !candidate.goal_match, candidate.index));
    ranked
}

fn goal_matches(node: &Node, goal: Option<&str>) -> bool {
    let Some(goal) = goal.map(str::trim).filter(|value| !value.is_empty()) else {
        return false;
    };

    let name = node.name.to_lowercase();
    if name.contains(&goal.to_lowercase()) {
        return true;
    }

    goal.split_whitespace()
        .filter(|term| term.len() > 2)
        .any(|term| name.contains(&term.to_lowercase()))
}

fn render_content(observation: &Observation, selected: &[usize], omitted: usize) -> String {
    let mut indices = selected.to_vec();
    indices.sort_unstable();

    let mut content = indices
        .iter()
        .map(|&index| observation.nodes[index].render_line())
        .collect::<Vec<_>>()
        .join("\n");

    if omitted > 0 {
        if !content.is_empty() {
            content.push('\n');
        }
        let suffix = if omitted == 1 { "" } else { "s" };
        content.push_str(&format!(
            "... {omitted} more item{suffix} hidden by the token budget"
        ));
    }

    content
}

/// Convenience helper that uses the default approximate token counter.
///
/// # Errors
///
/// See [`budget`].
pub fn budget_with_default_counter(
    observation: &Observation,
    options: &BudgetOptions,
) -> Result<BudgetedObservation> {
    budget(observation, options, &ApproxTokenCounter::default())
}

#[cfg(test)]
mod tests {
    use super::{BudgetOptions, budget, budget_with_default_counter, rank_nodes};
    use crate::observation::{Node, Observation};
    use crate::tokens::{ApproxTokenCounter, TokenCounter};

    fn node(id: &str, role: &str, name: &str, interactive: bool) -> Node {
        Node {
            id: id.to_owned(),
            role: role.to_owned(),
            name: name.to_owned(),
            value: None,
            interactive,
            priority: None,
            sensitive: false,
        }
    }

    fn observation() -> Observation {
        Observation {
            document: "d1".to_owned(),
            mode: Default::default(),
            url: Some("https://example.test".to_owned()),
            title: Some("Test shop".to_owned()),
            nodes: vec![
                node("e1", "heading", "Test shop", false),
                node("e2", "button", "Checkout", true),
                node("e3", "text", &"long page text ".repeat(70), false),
                node("e4", "dialog", "Cookie consent", false),
                node("e5", "textbox", "Email", true),
            ],
        }
    }

    #[test]
    fn ranking_prioritizes_dialogs_then_controls_then_headings_then_text() {
        let observation = observation();
        let ranked = rank_nodes(&observation, None);
        let ids: Vec<&str> = ranked
            .iter()
            .map(|candidate| observation.nodes[candidate.index].id.as_str())
            .collect();
        assert_eq!(ids, vec!["e4", "e2", "e5", "e1", "e3"]);
    }

    #[test]
    fn goal_breaks_ties_between_same_priority_nodes() {
        let mut observation = observation();
        observation.nodes = vec![
            node("save", "button", "Save", true),
            node("pay", "button", "Submit payment", true),
        ];
        let ranked = rank_nodes(&observation, Some("payment"));
        assert_eq!(observation.nodes[ranked[0].index].id, "pay");
    }

    #[test]
    fn report_is_complete_when_everything_fits() {
        let observation = observation();
        let result =
            budget_with_default_counter(&observation, &BudgetOptions::new(10_000)).unwrap();
        assert!(result.complete);
        assert_eq!(result.stats.nodes_included, observation.nodes.len());
        assert_eq!(result.stats.nodes_omitted, 0);
        assert!(result.next_cursor.is_none());
    }

    #[test]
    fn budget_is_a_hard_limit_and_reports_omissions() {
        let observation = observation();
        let limit = 60;
        let counter = ApproxTokenCounter::default();
        let result = budget(&observation, &BudgetOptions::new(limit), &counter).unwrap();

        assert!(!result.complete);
        assert!(result.budget.estimated_tokens <= limit);
        assert!(counter.count(&result.content) <= limit);
        assert!(result.stats.nodes_omitted > 0);
        assert!(result.content.contains("e4"));
        assert!(result.content.contains("e2"));
        assert!(result.content.contains("hidden by the token budget"));
        assert!(result.next_cursor.is_some());
    }

    #[test]
    fn cursor_retrieves_the_rest_without_losing_nodes() {
        let observation = observation();
        let first = budget_with_default_counter(&observation, &BudgetOptions::new(60)).unwrap();
        assert!(!first.complete);

        let second = budget_with_default_counter(
            &observation,
            &BudgetOptions::new(10_000).with_cursor(first.next_cursor.unwrap()),
        )
        .unwrap();

        assert!(second.complete);
        assert_eq!(
            first.stats.nodes_included + second.stats.nodes_included,
            observation.nodes.len()
        );
    }

    #[test]
    fn zero_budget_is_rejected() {
        let observation = observation();
        assert!(budget_with_default_counter(&observation, &BudgetOptions::new(0)).is_err());
    }

    #[test]
    fn cursor_past_the_end_is_rejected() {
        let observation = observation();
        assert!(
            budget_with_default_counter(&observation, &BudgetOptions::new(100).with_cursor(99))
                .is_err()
        );
    }

    #[test]
    fn tiny_budget_never_overflows() {
        let observation = observation();
        let result = budget_with_default_counter(&observation, &BudgetOptions::new(1)).unwrap();
        assert_eq!(result.budget.estimated_tokens, 0);
        assert_eq!(result.content, "");
        assert!(!result.complete);
        assert_eq!(result.next_cursor, Some(0));
    }
}
