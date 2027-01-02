//! Identifiers that stay the same while a page changes.
//!
//! A wrong match can make an agent click the wrong button, while a new identifier only costs a few
//! tokens. Whenever there is doubt, an item gets a new identifier.

use std::collections::{HashMap, HashSet};

use crate::observation::REDACTED;
use crate::observe::{Item, RawPage};

/// What is remembered about an item from the previous view.
#[derive(Debug, Clone)]
struct Known {
    id: String,
    element: Option<i64>,
    likeness: Likeness,
}

/// Everything that must be equal before a rebuilt element may keep its identifier.
type Likeness = (usize, String, String, String);

/// Gives identifiers to the items of one page over time.
#[derive(Debug, Default)]
pub struct IdTracker {
    epoch: u32,
    document: String,
    /// Number of each loaded frame document. The main frame is 0.
    frames: HashMap<String, usize>,
    /// Last number used in each frame.
    last: HashMap<usize, u64>,
    by_element: HashMap<(usize, i64), String>,
    /// Fields that were sensitive once. A page can turn a password field into a text field.
    sensitive: HashSet<(usize, i64)>,
    previous: Vec<Known>,
}

impl IdTracker {
    /// Create a tracker without any history.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Identifier of the current document, such as `d1`.
    #[must_use]
    pub fn document(&self) -> String {
        format!("d{}", self.epoch)
    }

    /// The frame document and element that an identifier of the current document belongs to.
    pub(crate) fn element_of(&self, id: &str) -> Option<(&str, i64)> {
        let (number, element) = self
            .by_element
            .iter()
            .find_map(|(key, known)| (known == id).then_some(*key))?;
        let (frame, _) = self.frames.iter().find(|(_, known)| **known == number)?;
        Some((frame, element))
    }

    /// Set the identifier of every item and hide values of fields that were sensitive before.
    pub fn assign(&mut self, page: &RawPage, items: &mut [Item]) {
        let document = page.frames.first().map_or("", |main| &main.document);
        if self.epoch == 0 || document != self.document {
            // Numbers continue, so an identifier from an old page can never mean a new item.
            *self = Self {
                epoch: self.epoch + 1,
                document: document.to_owned(),
                last: std::mem::take(&mut self.last),
                ..Self::default()
            };
        }

        let numbers: Vec<usize> = page
            .frames
            .iter()
            .map(|frame| {
                let next = self.frames.len();
                *self.frames.entry(frame.document.clone()).or_insert(next)
            })
            .collect();
        let likeness = |item: &Item| {
            (
                numbers[item.frame],
                item.node.role.clone(),
                item.node.name.clone(),
                item.context.clone(),
            )
        };

        // First, items whose element the browser still knows.
        let mut used = HashSet::new();
        for item in items.iter_mut() {
            item.node.id.clear();
            let Some(element) = item.element else {
                continue;
            };
            let key = (numbers[item.frame], element);
            if item.node.sensitive {
                self.sensitive.insert(key);
            } else if self.sensitive.contains(&key) {
                item.node.sensitive = true;
                if item.node.value.is_some() {
                    item.node.value = Some(REDACTED.to_owned());
                }
            }
            if let Some(id) = self.by_element.get(&key)
                && used.insert(id.clone())
            {
                item.node.id.clone_from(id);
            }
        }

        // Then, rebuilt items: exactly one lost and exactly one new item that are alike.
        let present: HashSet<(usize, i64)> = items
            .iter()
            .filter_map(|item| Some((numbers[item.frame], item.element?)))
            .collect();
        let mut lost: HashMap<&Likeness, Vec<&str>> = HashMap::new();
        for known in &self.previous {
            let still_here = known
                .element
                .is_some_and(|element| present.contains(&(known.likeness.0, element)));
            if !still_here && !used.contains(&known.id) {
                lost.entry(&known.likeness).or_default().push(&known.id);
            }
        }
        let mut fresh: HashMap<Likeness, usize> = HashMap::new();
        // An equal item that kept its identifier makes the match doubtful too.
        for item in items.iter() {
            *fresh.entry(likeness(item)).or_default() += 1;
        }
        let mut reused: Vec<(usize, String)> = Vec::new();
        for (index, item) in items.iter().enumerate() {
            let like = likeness(item);
            if item.node.id.is_empty()
                && fresh.get(&like) == Some(&1)
                && let Some([id]) = lost.get(&like).map(Vec::as_slice)
            {
                reused.push((index, (*id).to_owned()));
            }
        }
        for (index, id) in reused {
            items[index].node.id = id;
        }

        for item in items.iter_mut() {
            let frame = numbers[item.frame];
            if item.node.id.is_empty() {
                let last = self.last.entry(frame).or_default();
                *last += 1;
                item.node.id = if frame == 0 {
                    format!("e{last}")
                } else {
                    format!("f{frame}/e{last}")
                };
            }
            if let Some(element) = item.element {
                self.by_element
                    .insert((frame, element), item.node.id.clone());
            }
        }
        self.previous = items
            .iter()
            .map(|item| Known {
                id: item.node.id.clone(),
                element: item.element,
                likeness: likeness(item),
            })
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::observation::Node;
    use crate::observe::RawFrame;

    fn page(document: &str) -> RawPage {
        RawPage {
            frames: vec![RawFrame {
                document: document.to_owned(),
                ..RawFrame::default()
            }],
            ..RawPage::default()
        }
    }

    fn button(name: &str, element: i64, context: &str) -> Item {
        Item {
            node: Node {
                id: String::new(),
                role: "button".to_owned(),
                name: name.to_owned(),
                value: None,
                interactive: true,
                priority: None,
                sensitive: false,
                states: Vec::new(),
                context: None,
            },
            depth: 1,
            frame: 0,
            element: Some(element),
            context: context.to_owned(),
        }
    }

    fn ids(tracker: &mut IdTracker, document: &str, items: &[Item]) -> Vec<String> {
        let mut items = items.to_vec();
        tracker.assign(&page(document), &mut items);
        items.into_iter().map(|item| item.node.id).collect()
    }

    #[test]
    fn elements_keep_identifiers_when_moved_or_renamed() {
        let mut tracker = IdTracker::new();
        let (a, b) = (button("Delete", 1, ""), button("Delete", 2, ""));
        assert_eq!(
            ids(&mut tracker, "x", &[a.clone(), b.clone()]),
            ["e1", "e2"]
        );
        assert_eq!(ids(&mut tracker, "x", &[b, a]), ["e2", "e1"]);
        let renamed = button("Deleted", 1, "");
        assert_eq!(ids(&mut tracker, "x", &[renamed]), ["e1"]);
    }

    #[test]
    fn a_rebuilt_table_keeps_identifiers_through_its_rows() {
        let mut tracker = IdTracker::new();
        let before = [button("Add", 1, "Pen"), button("Add", 2, "Bag")];
        let after = [button("Add", 12, "Bag"), button("Add", 11, "Pen")];
        assert_eq!(ids(&mut tracker, "x", &before), ["e1", "e2"]);
        assert_eq!(ids(&mut tracker, "x", &after), ["e2", "e1"]);
    }

    #[test]
    fn doubt_gives_new_identifiers() {
        let mut tracker = IdTracker::new();
        let before = [button("Delete", 1, ""), button("Delete", 2, "")];
        let after = [button("Delete", 11, ""), button("Delete", 12, "")];
        assert_eq!(ids(&mut tracker, "x", &before), ["e1", "e2"]);
        assert_eq!(ids(&mut tracker, "x", &after), ["e3", "e4"]);

        // The same name next to something else is a different button.
        let mut tracker = IdTracker::new();
        ids(&mut tracker, "x", &[button("Delete", 1, "Invoice 1")]);
        let other = [button("Delete", 2, "Invoice 2")];
        assert_eq!(ids(&mut tracker, "x", &other), ["e2"]);
    }

    #[test]
    fn a_new_document_starts_over_under_a_new_name() {
        let mut tracker = IdTracker::new();
        ids(&mut tracker, "x", &[button("Save", 1, "")]);
        assert_eq!(tracker.document(), "d1");
        ids(&mut tracker, "y", &[button("Save", 1, "")]);
        assert_eq!(tracker.document(), "d2");
        assert_eq!(ids(&mut tracker, "y", &[button("Save", 1, "")]), ["e2"]);
    }

    #[test]
    fn a_shown_password_stays_hidden() {
        let mut tracker = IdTracker::new();
        let mut field = button("Password", 1, "");
        field.node.sensitive = true;
        tracker.assign(&page("x"), &mut [field]);

        let mut shown = [button("Password", 1, "")];
        shown[0].node.value = Some("hunter2".to_owned());
        tracker.assign(&page("x"), &mut shown);
        assert!(shown[0].node.sensitive);
        assert_eq!(shown[0].node.value.as_deref(), Some(REDACTED));
    }
}
