//! Change reports that an agent can apply to the view it already has.
//!
//! Unlike [`crate::delta`], which compares any two observations, these reports also say where new
//! items belong, and removals are written as ranges.

use std::collections::{HashMap, HashSet};

use crate::observation::{Node, Observation};

/// What the caller of a session was told about a page.
#[derive(Debug, Default)]
pub struct Known {
    last: Option<Observation>,
    items: HashMap<String, Last>,
    views: u64,
}

/// An item as the caller last knew it.
#[derive(Debug)]
struct Last {
    node: Node,
    view: u64,
    position: usize,
}

impl Known {
    /// The newest view that the caller knows.
    #[must_use]
    pub fn last(&self) -> Option<&Observation> {
        self.last.as_ref()
    }

    /// The caller knows this view from now on.
    pub fn learn(&mut self, view: &Observation) {
        if self
            .last
            .as_ref()
            .is_some_and(|last| last.document != view.document)
        {
            self.items.clear();
        }
        self.views += 1;
        for (position, node) in view.nodes.iter().enumerate() {
            let last = Last {
                node: node.clone(),
                view: self.views,
                position,
            };
            self.items.insert(node.id.clone(), last);
        }
        self.last = Some(view.clone());
    }

    /// Describe how the view that the caller knows became `after`, or return `None` when they are
    /// different documents.
    ///
    /// Lines start with `@` (the following items come after this one), `+` (new), `^` (known from
    /// before and back again, or moved), `~` (changed) or `-` (gone). `e3-e8` means this item and
    /// all up to the other, in the order of the last view that had them. `^` without text means
    /// that the items look exactly as before. Applied in this order, the lines give the new view.
    #[must_use]
    pub fn describe(&self, after: &Observation) -> Option<Vec<String>> {
        let before = self.last.as_ref()?;
        if before.document != after.document {
            return None;
        }
        let old: HashMap<&str, (usize, &Node)> = before
            .nodes
            .iter()
            .enumerate()
            .map(|(index, node)| (node.id.as_str(), (index, node)))
            .collect();
        let in_place = unmoved(&old, &after.nodes);

        let mut lines = Vec::new();
        // Gone items, and moved items, which are added again below.
        let mut index = 0;
        while index < before.nodes.len() {
            let gone = |index: usize| {
                before
                    .nodes
                    .get(index)
                    .is_some_and(|node| !in_place.contains(node.id.as_str()))
            };
            if !gone(index) {
                index += 1;
                continue;
            }
            let start = index;
            while gone(index) {
                index += 1;
            }
            let (first, last) = (&before.nodes[start].id, &before.nodes[index - 1].id);
            lines.push(format!("- {}", range(first, last)));
        }

        let mut adding = false;
        let mut index = 0;
        while let Some(node) = after.nodes.get(index) {
            index += 1;
            if in_place.contains(node.id.as_str()) {
                adding = false;
                if old[node.id.as_str()].1 != node {
                    lines.push(format!("~ {}", node.render_line()));
                }
                continue;
            }
            if !adding {
                let place = match index {
                    1 => "the start",
                    _ => &after.nodes[index - 2].id,
                };
                lines.push(format!("@ after {place}"));
                adding = true;
            }
            let Some(known) = self.items.get(&node.id) else {
                lines.push(format!("+ {}", node.render_line()));
                continue;
            };
            if known.node != *node {
                lines.push(format!("^ {}", node.render_line()));
                continue;
            }
            // All following items that also stood next to each other before.
            let mut position = known.position;
            while let Some(next) = after.nodes.get(index)
                && !in_place.contains(next.id.as_str())
                && self.items.get(&next.id).is_some_and(|last| {
                    last.view == known.view && last.position == position + 1 && last.node == *next
                })
            {
                position += 1;
                index += 1;
            }
            lines.push(format!("^ {}", range(&node.id, &after.nodes[index - 1].id)));
        }
        Some(lines)
    }
}

fn range(first: &str, last: &str) -> String {
    if first == last {
        first.to_owned()
    } else {
        format!("{first}-{last}")
    }
}

/// The largest set of items that are in both views and in the same order.
fn unmoved<'a>(old: &HashMap<&str, (usize, &Node)>, after: &'a [Node]) -> HashSet<&'a str> {
    let kept: Vec<(&str, usize)> = after
        .iter()
        .filter_map(|node| Some((node.id.as_str(), old.get(node.id.as_str())?.0)))
        .collect();
    // Longest increasing run of old positions. `ends[n]` ends the best run of length n + 1.
    let mut ends: Vec<usize> = Vec::new();
    let mut before: Vec<Option<usize>> = vec![None; kept.len()];
    for (index, (_, position)) in kept.iter().enumerate() {
        let length = ends.partition_point(|&end| kept[end].1 < *position);
        before[index] = length.checked_sub(1).map(|shorter| ends[shorter]);
        if length == ends.len() {
            ends.push(index);
        } else {
            ends[length] = index;
        }
    }
    let mut same = HashSet::new();
    let mut next = ends.last().copied();
    while let Some(index) = next {
        same.insert(kept[index].0);
        next = before[index];
    }
    same
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn view(items: &[(u32, u32)]) -> Observation {
        let nodes: Vec<_> = items
            .iter()
            .map(|(id, text)| {
                json!({"id": format!("e{id}"), "role": "text", "name": text.to_string()})
            })
            .collect();
        serde_json::from_value(json!({"document": "d1", "nodes": nodes})).unwrap()
    }

    /// What an agent does in its head: change its old lines by following the report.
    #[derive(Default)]
    struct Agent {
        /// Every view it had, oldest first.
        views: Vec<Vec<String>>,
        /// The newest line of each item.
        lines: HashMap<String, String>,
    }

    impl Agent {
        fn read(&mut self, lines: Vec<String>) {
            for line in &lines {
                self.lines.insert(id_of(line), line.clone());
            }
            self.views.push(lines);
        }

        fn apply(&mut self, report: &[String]) {
            let mut lines = self.views.last().unwrap().clone();
            let mut place = 0;
            for entry in report {
                let (mark, rest) = entry.split_at(2);
                match mark {
                    "- " => {
                        let (first, last) = find_range(&lines, rest).unwrap();
                        lines.drain(first..=last);
                    }
                    "~ " => {
                        let index = find(&lines, &id_of(rest)).unwrap();
                        lines[index] = rest.to_owned();
                    }
                    "@ " => {
                        let after = rest.strip_prefix("after ").unwrap();
                        place = match after {
                            "the start" => 0,
                            id => find(&lines, id).unwrap() + 1,
                        };
                    }
                    "^ " if !rest.contains(' ') => {
                        let mut views = self.views.iter().rev();
                        let (view, (first, last)) = views
                            .find_map(|view| Some((view, find_range(view, rest)?)))
                            .unwrap();
                        for line in &view[first..=last] {
                            lines.insert(place, self.lines[&id_of(line)].clone());
                            place += 1;
                        }
                    }
                    "+ " | "^ " => {
                        lines.insert(place, rest.to_owned());
                        place += 1;
                    }
                    other => panic!("unknown mark {other}"),
                }
            }
            self.read(lines);
        }
    }

    fn id_of(line: &str) -> String {
        line.split(' ').next().unwrap().to_owned()
    }

    fn find(lines: &[String], id: &str) -> Option<usize> {
        lines.iter().position(|line| id_of(line) == id)
    }

    fn find_range(lines: &[String], range: &str) -> Option<(usize, usize)> {
        let (first, last) = range.split_once('-').unwrap_or((range, range));
        Some((find(lines, first)?, find(lines, last)?))
    }

    fn lines_of(view: &Observation) -> Vec<String> {
        view.nodes.iter().map(Node::render_line).collect()
    }

    #[test]
    fn reports_applied_to_the_first_view_give_every_later_view() {
        // A small repeatable random source, so that a failure can be repeated.
        let mut state = 7_u32;
        let mut random = |limit: u32| {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (state >> 16) % limit
        };
        for _ in 0..1_000 {
            let mut items: Vec<(u32, u32)> = (0..random(12)).map(|id| (id, random(3))).collect();
            let mut gone: Vec<(u32, u32)> = Vec::new();
            let (mut known, mut agent) = (Known::default(), Agent::default());
            known.learn(&view(&items));
            agent.read(lines_of(&view(&items)));
            for round in 1..6 {
                // A dialog hides everything, or some items vanish.
                let all = random(4) == 0;
                let mut next = Vec::new();
                for (id, text) in items {
                    if all || random(4) == 0 {
                        gone.push((id, text));
                    } else {
                        next.push((id, text + u32::from(random(4) == 0)));
                    }
                }
                // Together at one place, or each somewhere else.
                if random(2) == 0 {
                    let place = random(u32::try_from(next.len()).unwrap() + 1) as usize;
                    next.splice(place..place, gone.drain(..));
                } else {
                    for item in std::mem::take(&mut gone) {
                        if random(2) == 0 {
                            let place = random(u32::try_from(next.len()).unwrap() + 1) as usize;
                            next.insert(place, (item.0, item.1 + u32::from(random(4) == 0)));
                        } else {
                            gone.push(item);
                        }
                    }
                }
                for id in round * 100..round * 100 + random(4) {
                    let place = random(u32::try_from(next.len()).unwrap() + 1) as usize;
                    next.insert(place, (id, random(3)));
                }
                if next.len() > 1 && random(3) == 0 {
                    let from = random(u32::try_from(next.len()).unwrap()) as usize;
                    let moved = next.remove(from);
                    let to = random(u32::try_from(next.len()).unwrap() + 1) as usize;
                    next.insert(to, moved);
                }
                let after = view(&next);
                let report = known.describe(&after).unwrap();
                agent.apply(&report);
                assert_eq!(
                    *agent.views.last().unwrap(),
                    lines_of(&after),
                    "{report:#?}"
                );
                known.learn(&after);
                items = next;
            }
        }
    }

    #[test]
    fn a_page_behind_a_dialog_comes_back_in_one_line() {
        let page = view(&[(1, 0), (2, 0), (3, 0), (4, 0)]);
        let dialog = view(&[(9, 0)]);
        let later = view(&[(1, 0), (2, 0), (3, 5), (4, 0)]);
        let mut known = Known::default();
        known.learn(&page);
        assert_eq!(
            known.describe(&dialog).unwrap(),
            ["- e1-e4", "@ after the start", "+ e9 text \"0\""]
        );
        known.learn(&dialog);
        assert_eq!(
            known.describe(&later).unwrap(),
            [
                "- e9",
                "@ after the start",
                "^ e1-e2",
                "^ e3 text \"5\"",
                "^ e4"
            ]
        );
    }

    #[test]
    fn long_removals_are_short() {
        let before = view(&[(1, 0), (2, 0), (3, 0), (4, 0), (5, 0)]);
        let after = view(&[(1, 0), (5, 1)]);
        let mut known = Known::default();
        known.learn(&before);
        assert_eq!(
            known.describe(&after).unwrap(),
            ["- e2-e4", "~ e5 text \"1\""]
        );
        assert!(known.describe(&before).unwrap().is_empty());
    }
}
