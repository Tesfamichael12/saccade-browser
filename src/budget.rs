//! Budgeted observation: priority ranking, explicit completeness and continuation cursors.
//!
//! The budget is applied as a hard limit on the estimated token count of the rendered
//! `.content` string. The result always states whether it is complete and how many items were
//! omitted. A caller continues with `next_cursor`, which holds a position in the ranked order and a
//! fingerprint of that order, so it is refused after the page or the goal has changed.

use serde::{Deserialize, Serialize};

use crate::PROTOCOL_VERSION;
use crate::error::{Error, Result};
use crate::observation::{Node, NodePriority, Observation, ObservationMode};
use crate::tokens::{O200kTokenCounter, TokenCounter};

/// Options controlling how an observation is fitted to a token budget.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BudgetOptions {
    /// Hard upper bound for estimated tokens in the rendered content.
    pub max_tokens: usize,
    /// Optional goal used to rank matching nodes ahead of everything except messages and dialogs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal: Option<String>,
    /// `next_cursor` of an earlier partial observation, to continue it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

impl BudgetOptions {
    /// Create budget options with a token limit.
    #[must_use]
    pub fn new(max_tokens: usize) -> Self {
        Self {
            max_tokens,
            goal: None,
            cursor: None,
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
    pub fn with_cursor(mut self, cursor: impl Into<String>) -> Self {
        self.cursor = Some(cursor.into());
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

/// An item whose text was shortened because it is larger than the whole budget.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TruncatedNode {
    /// Identifier of the shortened item.
    pub id: String,
    /// Characters of name and value that were left out.
    pub hidden_chars: usize,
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
    /// True when no nodes remain after this page and no item was shortened.
    pub complete: bool,
    /// Token accounting for this response.
    pub budget: BudgetStats,
    /// Node and reference accounting.
    pub stats: ObservationStats,
    /// Rendered compact view, never exceeding the token budget when non-empty.
    pub content: String,
    /// Items shown with shortened text. Request the same cursor with a larger budget to read them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub truncated: Vec<TruncatedNode>,
    /// Text to pass as `cursor` to retrieve the next page, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
}

/// Fit an observation into a token budget.
///
/// Nodes are ranked with messages and dialogs first, then by how well they match the goal, then by
/// priority (controls, headings, text) and original document order. The result is rendered in
/// document order. A continuation cursor is returned whenever nodes remain, and `complete` is only true when nothing was omitted or cut.
///
/// Every successful page that has nodes left to show includes at least one of them, so following
/// `next_cursor` always reaches the end. An item larger than the whole budget is shortened and
/// listed in `truncated`; its identifier is never cut.
///
/// # Errors
///
/// Returns an error if the observation is invalid, `max_tokens` is zero, the cursor is damaged or
/// belongs to another view, or the budget cannot fit even the identifier of the next node.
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
    let fingerprint = fingerprint(observation, options.goal.as_deref(), &ranked);
    let start = match &options.cursor {
        Some(cursor) => read_cursor(cursor, fingerprint, total_ranked)?,
        None => 0,
    };

    let remaining: Vec<usize> = ranked
        .iter()
        .skip(start)
        .map(|candidate| candidate.index)
        .collect();
    let included = count_that_fits(observation, &remaining, options.max_tokens, counter);
    let mut selected = remaining[..included].to_vec();

    let mut truncated = Vec::new();
    let content = if let (true, Some(next)) = (selected.is_empty(), ranked.get(start)) {
        let node = &observation.nodes[next.index];
        let remaining = total_ranked - (start + 1);
        let (content, hidden_chars) = fit_shortened(node, remaining, options.max_tokens, counter)?;
        selected.push(next.index);
        truncated.push(TruncatedNode {
            id: node.id.clone(),
            hidden_chars,
        });
        content
    } else {
        let omitted = total_ranked - (start + selected.len());
        render_content(observation, &selected, omitted)
    };
    let omitted = total_ranked - (start + selected.len());

    let included_ranked = selected.len();
    let interactive_included = selected
        .iter()
        .filter(|&&index| observation.nodes[index].interactive)
        .count();
    let interactive_omitted = ranked
        .iter()
        .skip(start + included_ranked)
        .filter(|candidate| observation.nodes[candidate.index].interactive)
        .count();

    let complete = omitted == 0 && truncated.is_empty();
    let next_cursor =
        (omitted > 0).then(|| format!("v1.{}.{fingerprint:08x}", start + included_ranked));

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
        truncated,
        next_cursor,
    })
}

/// Short number for one ranked order (32-bit FNV-1a). It finds mistakes and does not stop attacks.
fn fingerprint(observation: &Observation, goal: Option<&str>, ranked: &[RankedNode]) -> u32 {
    let mut hash = 2_166_136_261_u32;
    let mut add = |line: &str| {
        for byte in line.bytes().chain(*b"\n") {
            hash = (hash ^ u32::from(byte)).wrapping_mul(16_777_619);
        }
    };
    add(&observation.document);
    add(goal.unwrap_or_default());
    for candidate in ranked {
        add(&observation.nodes[candidate.index].render_line());
    }
    hash
}

/// Position in a cursor of the form `v1.<position>.<fingerprint>`.
fn read_cursor(cursor: &str, fingerprint: u32, total: usize) -> Result<usize> {
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let parts: Vec<&str> = cursor.split('.').collect();
    let ["v1", position, mark] = parts[..] else {
        return Err(Error::InvalidCursor);
    };
    let hex = |byte: u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte);
    if !digits(position) || mark.len() != 8 || !mark.bytes().all(hex) {
        return Err(Error::InvalidCursor);
    }
    if mark != format!("{fingerprint:08x}") {
        return Err(Error::StaleCursor);
    }
    position
        .parse()
        .ok()
        .filter(|&position| position <= total)
        .ok_or(Error::InvalidCursor)
}

#[derive(Debug, Clone)]
struct RankedNode {
    index: usize,
    priority: NodePriority,
    goal_score: usize,
}

/// Messages and dialogs first, because they can block everything else. Then the best goal matches,
/// then by priority and place on the page.
fn rank_nodes(observation: &Observation, goal: Option<&str>) -> Vec<RankedNode> {
    let goal = goal.map(Goal::new);
    let mut ranked: Vec<RankedNode> = observation
        .nodes
        .iter()
        .enumerate()
        .map(|(index, node)| RankedNode {
            index,
            priority: node.effective_priority(),
            goal_score: goal.as_ref().map_or(0, |goal| goal.score(node)),
        })
        .collect();

    ranked.sort_by_key(|candidate| {
        (
            candidate.priority != NodePriority::Dialog,
            std::cmp::Reverse(candidate.goal_score),
            candidate.priority,
            candidate.index,
        )
    });
    ranked
}

/// Characters between words, for matching a goal.
const BETWEEN_WORDS: [char; 18] = [
    ' ', '\t', '\n', '\r', ',', '.', ';', ':', '!', '?', '(', ')', '"', '\'', '፣', '።', '፤', '፡',
];

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(BETWEEN_WORDS).filter(|word| !word.is_empty())
}

/// What the agent looks for, in lower case.
struct Goal {
    phrase: String,
}

impl Goal {
    fn new(goal: &str) -> Self {
        let phrase = goal.trim().to_lowercase();
        Self {
            phrase: phrase.replace(['\t', '\n', '\r'], " "),
        }
    }

    /// How well a node fits: 3 for the whole phrase, and for each word of the goal 2 when the node
    /// has the same word, or 1 when it is a part of the text.
    fn score(&self, node: &Node) -> usize {
        if self.phrase.is_empty() {
            return 0;
        }
        // A line break keeps a goal from matching across the two texts.
        let context = node.context.as_deref().unwrap_or_default();
        let text = format!("{}\n{context}", node.name).to_lowercase();
        let phrase = if text.contains(&self.phrase) { 3 } else { 0 };
        let each = words(&self.phrase).map(|word| {
            if words(&text).any(|other| other == word) {
                2
            } else {
                usize::from(is_distinctive(word) && text.contains(word))
            }
        });
        phrase + each.sum::<usize>()
    }
}

/// Very short words are part of many others. Amharic words need fewer letters than English ones.
fn is_distinctive(word: &str) -> bool {
    word.chars().count() >= if word.is_ascii() { 3 } else { 2 }
}

fn render_content(observation: &Observation, selected: &[usize], omitted: usize) -> String {
    let mut indices = selected.to_vec();
    indices.sort_unstable();

    let mut content = indices
        .iter()
        .map(|&index| observation.nodes[index].render_line())
        .collect::<Vec<_>>()
        .join("\n");

    push_omission_marker(&mut content, omitted);
    content
}

/// How many of the ranked `remaining` nodes fit in one page.
///
/// Everything is tried first, because a complete page needs no omission marker. Otherwise this is a
/// binary search, so a large page is rendered a few times instead of once per node. Every candidate
/// is checked with a full count: a tokenizer may join text across lines, so adding up separate line
/// counts would not prove that the limit holds.
fn count_that_fits(
    observation: &Observation,
    remaining: &[usize],
    max_tokens: usize,
    counter: &dyn TokenCounter,
) -> usize {
    let fits = |included: usize| {
        let content = render_content(
            observation,
            &remaining[..included],
            remaining.len() - included,
        );
        counter.fits(&content, max_tokens)
    };

    if fits(remaining.len()) {
        return remaining.len();
    }

    let (mut low, mut high) = (0, remaining.len() - 1);
    while low < high {
        let middle = low + (high - low).div_ceil(2);
        if fits(middle) {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    low
}

fn push_omission_marker(content: &mut String, omitted: usize) {
    if omitted == 0 {
        return;
    }
    if !content.is_empty() {
        content.push('\n');
    }
    let suffix = if omitted == 1 { "" } else { "s" };
    content.push_str(&format!(
        "... {omitted} more item{suffix} hidden by the token budget"
    ));
}

/// Keep as much of one oversized node as fits, returning the content and hidden character count.
fn fit_shortened(
    node: &Node,
    omitted: usize,
    max_tokens: usize,
    counter: &dyn TokenCounter,
) -> Result<(String, usize)> {
    let render = |keep: usize| {
        let mut content = node.render_shortened(keep);
        push_omission_marker(&mut content, omitted);
        content
    };

    let total = node.text_chars();
    let smallest = render(0);
    let smallest_count = counter.count(&smallest);
    if smallest_count > max_tokens {
        // A short item can be smaller uncut than with its cut marker.
        let minimum = smallest_count.min(counter.count(&render(total)));
        return Err(Error::BudgetTooSmall {
            max_tokens,
            minimum,
        });
    }

    // `best` only ever holds content that was counted and fits, so the limit holds even for a
    // tokenizer whose count does not grow evenly with the text.
    let mut best = (smallest, total);
    let (mut low, mut high) = (1, total.saturating_sub(1));
    while low <= high {
        let keep = low + (high - low) / 2;
        let content = render(keep);
        if counter.fits(&content, max_tokens) {
            best = (content, total - keep);
            low = keep + 1;
        } else {
            high = keep - 1;
        }
    }
    Ok(best)
}

/// Convenience helper that uses the default token counter, [`O200kTokenCounter`].
///
/// # Errors
///
/// See [`budget`].
pub fn budget_with_default_counter(
    observation: &Observation,
    options: &BudgetOptions,
) -> Result<BudgetedObservation> {
    budget(observation, options, &O200kTokenCounter)
}

#[cfg(test)]
mod tests {
    use super::{
        BudgetOptions, BudgetedObservation, budget, fingerprint, is_distinctive, rank_nodes,
    };
    use crate::error::{Error, Result};
    use crate::observation::{Node, Observation};
    use crate::tokens::{ApproxTokenCounter, O200kTokenCounter, TokenCounter};

    fn approx_budget(page: &Observation, options: &BudgetOptions) -> Result<BudgetedObservation> {
        budget(page, options, &ApproxTokenCounter::default())
    }

    fn node(id: &str, role: &str, name: &str, interactive: bool) -> Node {
        Node {
            id: id.to_owned(),
            role: role.to_owned(),
            name: name.to_owned(),
            value: None,
            interactive,
            priority: None,
            sensitive: false,
            states: Vec::new(),
            context: None,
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
    fn the_best_goal_match_comes_first() {
        let mut observation = observation();
        let add = |id: &str, context: &str| {
            let mut button = node(id, "button", "Add", true);
            button.context = Some(context.to_owned());
            button
        };
        observation.nodes = vec![
            add("other", "Notebook 13 110 birr"),
            add("wanted", "Notebook 1, 50 birr"),
            node("fact", "text", "Notebook 1 has lines", false),
            node("menu", "button", "Menu", true),
            node("ask", "dialog", "Cookies", false),
        ];
        let order = |goal: &str| -> Vec<String> {
            rank_nodes(&observation, Some(goal))
                .iter()
                .map(|ranked| observation.nodes[ranked.index].id.clone())
                .collect()
        };
        assert_eq!(
            order("add Notebook 1"),
            ["ask", "wanted", "other", "fact", "menu"]
        );
        // Without any match, the normal order stays.
        assert_eq!(order("x"), ["ask", "other", "wanted", "menu", "fact"]);
        // One Amharic letter is in almost every text, two can be a word.
        assert!(!is_distinctive("ሰ") && is_distinctive("ቤት") && !is_distinctive("to"));
    }

    #[test]
    fn report_is_complete_when_everything_fits() {
        let observation = observation();
        let result = approx_budget(&observation, &BudgetOptions::new(10_000)).unwrap();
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
        let first = approx_budget(&observation, &BudgetOptions::new(60)).unwrap();
        assert!(!first.complete);

        let second = approx_budget(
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
        assert!(approx_budget(&observation, &BudgetOptions::new(0)).is_err());
    }

    /// A cursor for a position in the view that `options` describe.
    fn cursor_at(observation: &Observation, options: &BudgetOptions, position: usize) -> String {
        let goal = options.goal.as_deref();
        let ranked = rank_nodes(observation, goal);
        format!(
            "v1.{position}.{:08x}",
            fingerprint(observation, goal, &ranked)
        )
    }

    #[test]
    fn damaged_cursors_are_rejected() {
        let observation = observation();
        let options = BudgetOptions::new(100);
        let good = cursor_at(&observation, &options, 1);
        assert!(approx_budget(&observation, &options.clone().with_cursor(&good)).is_ok());
        let far = cursor_at(&observation, &options, 99);
        let huge = good.replace("v1.1.", "v1.99999999999999999999999.");
        for bad in [
            "",
            "1",
            "v1",
            "v1.1",
            "v1.+1.00000000",
            "v1.1.0000000G",
            "v1.1.000",
            "v1.1.00000000.1",
            &good.replace("v1", "v2"),
            &good.replace("v1.1", "v1.-1"),
            &far,
            &huge,
        ] {
            let error = approx_budget(&observation, &options.clone().with_cursor(bad)).unwrap_err();
            assert_eq!(error.code(), "invalid_cursor", "{bad}");
        }
    }

    #[test]
    fn a_cursor_belongs_to_one_page_and_one_goal() {
        let observation = observation();
        let options = BudgetOptions::new(60).with_goal("pay");
        let cursor = approx_budget(&observation, &options)
            .unwrap()
            .next_cursor
            .unwrap();
        let larger = BudgetOptions::new(500)
            .with_goal("pay")
            .with_cursor(&cursor);
        assert!(approx_budget(&observation, &larger).is_ok());

        let code = |page: &Observation, options: &BudgetOptions| {
            let options = options.clone().with_cursor(&cursor);
            approx_budget(page, &options).unwrap_err().code().to_owned()
        };
        assert_eq!(code(&observation, &BudgetOptions::new(500)), "stale_cursor");
        let mut changed = observation.clone();
        changed.nodes[0].name.push('!');
        assert_eq!(code(&changed, &options), "stale_cursor");
        let mut other = observation;
        other.document = "d9".to_owned();
        assert_eq!(code(&other, &options), "stale_cursor");
    }

    #[test]
    fn impossible_budget_reports_the_smallest_one_that_works() {
        let observation = observation();
        let error = approx_budget(&observation, &BudgetOptions::new(1)).unwrap_err();
        let Error::BudgetTooSmall { minimum, .. } = error else {
            panic!("unexpected error: {error}");
        };

        assert!(approx_budget(&observation, &BudgetOptions::new(minimum - 1)).is_err());
        let result = approx_budget(&observation, &BudgetOptions::new(minimum)).unwrap();
        assert_eq!(result.stats.nodes_included, 1);
        assert!(result.content.starts_with("e4 dialog"));
    }

    #[test]
    fn oversized_item_is_shortened_and_paging_moves_on() {
        let mut observation = observation();
        observation.nodes = vec![
            node("e1", "button", "Pay", true),
            node("e2", "text", &"long page text ".repeat(70), false),
            node("e3", "text", "after", false),
        ];
        let options = BudgetOptions::new(60);
        let options = options
            .clone()
            .with_cursor(cursor_at(&observation, &options, 1));
        let page = approx_budget(&observation, &options).unwrap();

        assert!(page.content.starts_with("e2 text \"long page"));
        assert!(page.content.contains("characters hidden]"));
        assert!(page.budget.estimated_tokens <= 60);
        assert_eq!(page.truncated.len(), 1);
        assert_eq!(page.truncated[0].id, "e2");
        assert!(page.next_cursor.unwrap().starts_with("v1.2."));
        assert!(!page.complete);
    }

    #[test]
    fn a_shortened_last_item_is_not_reported_as_complete() {
        let mut observation = observation();
        observation.nodes = vec![node("e1", "text", &"word ".repeat(200), false)];
        let page = approx_budget(&observation, &BudgetOptions::new(30)).unwrap();
        assert!(!page.complete);
        assert_eq!(page.next_cursor, None);
        assert_eq!(page.stats.nodes_omitted, 0);
    }

    #[test]
    fn a_page_that_fits_whole_is_complete_even_if_one_item_less_would_not_fit() {
        // Dropping the tiny last item would add a marker that is longer than the item.
        let mut observation = observation();
        observation.nodes = vec![
            node("e1", "text", "first", false),
            node("e2", "text", "x", false),
        ];
        let everything = approx_budget(&observation, &BudgetOptions::new(1_000)).unwrap();
        let exact = BudgetOptions::new(everything.budget.estimated_tokens);
        let page = approx_budget(&observation, &exact).unwrap();
        assert!(page.complete);
        assert_eq!(page.stats.nodes_included, 2);
    }

    /// Counts unevenly on purpose, as real tokenizers do.
    struct UnevenCounter;

    impl TokenCounter for UnevenCounter {
        fn name(&self) -> &'static str {
            "uneven-test"
        }

        fn count(&self, text: &str) -> usize {
            text.chars().count() / 3 + text.chars().filter(|c| *c == 'a').count() % 7
        }
    }

    #[test]
    fn random_pages_always_page_to_the_end_within_budget() {
        // Small deterministic generator, so a failure can be reproduced from its seed.
        let mut state = 0x5ACC_ADE5_u64;
        let mut next = move |limit: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % limit as u64) as usize
        };
        let words = [
            "pay ",
            "cart ",
            "\u{1230}\u{120b}\u{121d} ",
            "a",
            "\"quoted\" ",
            "\n",
        ];
        let roles = ["button", "text", "heading", "dialog"];

        for case in 0..400 {
            let nodes: Vec<Node> = (0..next(25))
                .map(|index| {
                    let role = roles[next(roles.len())];
                    let word = words[next(words.len())];
                    let repeat = if next(5) == 0 { next(300) } else { next(6) };
                    node(
                        &format!("e{index}"),
                        role,
                        &word.repeat(repeat),
                        role == "button",
                    )
                })
                .collect();
            let observation = Observation {
                document: "d1".to_owned(),
                mode: Default::default(),
                url: None,
                title: None,
                nodes,
            };
            let limit = 35 + next(200);
            let counters: [&dyn TokenCounter; 3] = [
                &ApproxTokenCounter::default(),
                &UnevenCounter,
                &O200kTokenCounter,
            ];

            for counter in counters {
                let mut cursor = Some(String::new());
                let mut position = 0;
                let mut seen = Vec::new();
                while let Some(from) = cursor {
                    let mut options = BudgetOptions::new(limit);
                    options.cursor = (!from.is_empty()).then_some(from);
                    let page = budget(&observation, &options, counter).unwrap();
                    assert!(counter.count(&page.content) <= limit, "case {case}");
                    seen.extend(
                        page.content
                            .lines()
                            .filter(|line| !line.starts_with("... "))
                            .map(|line| line.split(' ').next().unwrap().to_owned()),
                    );
                    if let Some(following) = &page.next_cursor {
                        let following: usize =
                            following.split('.').nth(1).unwrap().parse().unwrap();
                        assert!(following > position, "case {case} did not advance");
                        position = following;
                    }
                    cursor = page.next_cursor;
                }

                let mut expected: Vec<String> =
                    observation.nodes.iter().map(|n| n.id.clone()).collect();
                expected.sort();
                seen.sort();
                assert_eq!(seen, expected, "case {case} lost or repeated an item");
            }
        }
    }
}
