//! The `look` view: one page as an agent reads it.

use crate::budget::{BudgetOptions, budget};
use crate::error::{Error, Result};
use crate::identity::IdTracker;
use crate::observation::{Node, Observation, ObservationMode, escape_text};
use crate::observe::{RawPage, clean};
use crate::tokens::TokenCounter;

const MAX_TITLE_CHARS: usize = 100;
const MAX_URL_CHARS: usize = 200;

/// A page with identified items.
#[derive(Debug, Clone)]
pub struct View {
    /// The items as an observation.
    pub observation: Observation,
    places: Vec<Place>,
}

/// Where an item is, in the same order as the items.
#[derive(Debug, Clone)]
pub(crate) struct Place {
    depth: usize,
    /// Position of its frame in the captured page.
    pub(crate) frame: usize,
    pub(crate) element: Option<i64>,
    context: String,
}

impl View {
    /// Clean a captured page and give its items identifiers.
    #[must_use]
    pub fn new(page: &RawPage, tracker: &mut IdTracker) -> Self {
        let mut items = clean(page);
        tracker.assign(page, &mut items);
        let (nodes, places): (Vec<Node>, Vec<Place>) = items
            .into_iter()
            .map(|item| {
                let place = Place {
                    depth: item.depth,
                    frame: item.frame,
                    element: item.element,
                    context: item.context,
                };
                (item.node, place)
            })
            .unzip();
        Self {
            observation: Observation {
                document: tracker.document(),
                mode: ObservationMode::AxFull,
                url: Some(page.url.clone()),
                title: Some(page.title.clone()),
                nodes,
            },
            places,
        }
    }

    pub(crate) fn place(&self, index: usize) -> &Place {
        &self.places[index]
    }

    /// Text around an item, such as the other cells of its row.
    pub(crate) fn context(&self, index: usize) -> &str {
        self.places.get(index).map_or("", |place| &place.context)
    }

    /// Change every text of the page that may be shown.
    pub(crate) fn rewrite(&mut self, change: impl Fn(&mut String)) {
        for node in &mut self.observation.nodes {
            change(&mut node.name);
            node.value.as_mut().map(&change);
            node.context.as_mut().map(&change);
        }
        self.observation.title.as_mut().map(&change);
        self.observation.url.as_mut().map(&change);
        for place in &mut self.places {
            change(&mut place.context);
        }
    }

    /// Only the named item and everything inside it.
    ///
    /// # Errors
    ///
    /// Returns `stale_ref` when the view has no such item.
    pub fn part(&self, id: &str) -> Result<Observation> {
        let start = self
            .observation
            .nodes
            .iter()
            .position(|node| node.id == id)
            .ok_or_else(|| Error::StaleRef(id.to_owned()))?;
        let inside = self.places[start + 1..]
            .iter()
            .take_while(|place| place.depth > self.places[start].depth)
            .count();
        Ok(Observation {
            nodes: self.observation.nodes[start..=start + inside].to_vec(),
            ..self.observation.clone()
        })
    }
}

/// Fit an observation to the limit and write it as text, with the page's title and address.
///
/// The limit covers everything that is printed: the complete text, its final line break and the notes
/// printed beside it.
///
/// # Errors
///
/// Returns the errors of [`budget`].
pub fn render_view(
    observation: &Observation,
    options: &BudgetOptions,
    notes: &[String],
    counter: &dyn TokenCounter,
) -> Result<String> {
    let mut answer = render_within(observation, options, notes, counter);
    // The advised limit is a sum of separate counts, so try it before giving it to anyone.
    while let Err(Error::BudgetTooSmall { minimum, .. }) = answer {
        let advised = BudgetOptions {
            max_tokens: minimum,
            ..options.clone()
        };
        answer = match render_within(observation, &advised, notes, counter) {
            Ok(_) => {
                return Err(Error::BudgetTooSmall {
                    max_tokens: options.max_tokens,
                    minimum,
                });
            }
            problem => problem,
        };
    }
    answer
}

fn render_within(
    observation: &Observation,
    options: &BudgetOptions,
    notes: &[String],
    counter: &dyn TokenCounter,
) -> Result<String> {
    let limit = options.max_tokens;
    let header = header(observation);
    let notes: String = notes.iter().map(|note| format!("note: {note}\n")).collect();
    let end = format!("\n{notes}");
    let mut reserved = counter.count(&format!(
        "{header}\n\n{}{end}",
        next_line(&format!("v1.{}.00000000", observation.nodes.len()))
    ));
    loop {
        let too_small = |minimum: usize| Error::BudgetTooSmall {
            max_tokens: limit,
            minimum: minimum + reserved,
        };
        let inner = BudgetOptions {
            // When nothing is left for the items, ask for one token to learn the real minimum.
            max_tokens: limit.saturating_sub(reserved).max(limit.min(1)),
            ..options.clone()
        };
        let result = budget(observation, &inner, counter).map_err(|problem| match problem {
            Error::BudgetTooSmall { minimum, .. } => too_small(minimum),
            other => other,
        })?;

        let mut text = header.clone();
        for line in result.content.lines() {
            text.push('\n');
            text.push_str(line);
        }
        if let Some(cursor) = result.next_cursor {
            text.push('\n');
            text.push_str(&next_line(&cursor));
        }
        let total = counter.count(&format!("{text}{end}"));
        if total <= limit {
            return Ok(text);
        }
        if reserved >= limit {
            return Err(too_small(1));
        }
        // Joining the parts can cost a token more than counting them separately.
        reserved += total - limit;
    }
}

fn next_line(cursor: &str) -> String {
    format!("next part: --cursor {cursor}")
}

fn header(observation: &Observation) -> String {
    let short = |text: &str, limit: usize| {
        let mut short: String = text.chars().take(limit).collect();
        if short.len() < text.len() {
            short.push('…');
        }
        escape_text(&short)
    };
    format!(
        "{} \"{}\" {}",
        observation.document,
        short(
            observation.title.as_deref().unwrap_or_default(),
            MAX_TITLE_CHARS
        ),
        short(
            observation.url.as_deref().unwrap_or_default(),
            MAX_URL_CHARS
        )
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::O200kTokenCounter;

    fn observation(count: usize) -> Observation {
        let node = |index: usize| {
            serde_json::json!({
                "id": format!("e{index}"), "role": "button", "name": format!("ግዛ {index}"),
                "interactive": true
            })
        };
        serde_json::from_value(serde_json::json!({
            "document": "d1", "mode": "ax-full", "title": "ሱቅ\ne9 button", "url": "http://x/",
            "nodes": (1..=count).map(node).collect::<Vec<_>>()
        }))
        .unwrap()
    }

    #[test]
    fn the_limit_covers_every_printed_token() {
        let observation = observation(60);
        let notes = ["the server answered with error 404".to_owned()];
        for (limit, notes) in (0..400).flat_map(|limit| [(limit, &notes[..0]), (limit, &notes)]) {
            let render = |limit| {
                let options = BudgetOptions::new(limit);
                render_view(&observation, &options, notes, &O200kTokenCounter)
            };
            match render(limit) {
                Ok(text) => {
                    let mut printed = format!("{text}\n");
                    for note in notes {
                        printed.push_str(&format!("note: {note}\n"));
                    }
                    assert!(O200kTokenCounter.count(&printed) <= limit);
                }
                Err(Error::BudgetTooSmall { minimum, .. }) => {
                    assert!(minimum > limit);
                    assert!(render(minimum).is_ok());
                }
                Err(problem) => assert!(limit == 0, "{problem}"),
            }
        }
    }

    #[test]
    fn a_title_cannot_add_a_line() {
        let text = render_view(
            &observation(1),
            &BudgetOptions::new(200),
            &[],
            &O200kTokenCounter,
        )
        .unwrap();
        assert_eq!(text.lines().count(), 2, "{text}");
    }
}
