//! From a captured page to a short list of useful items.
//!
//! Only capturing needs a browser. Everything here works on saved [`RawPage`] data, so it can be
//! tested without one and compared between implementations.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::observation::{Node, NodePriority, NodeState, REDACTED};

/// A page as captured from the browser, with secrets already removed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawPage {
    /// Final address after redirects.
    pub url: String,
    /// Page title.
    pub title: String,
    /// The main frame first, then every embedded frame.
    pub frames: Vec<RawFrame>,
}

/// One frame of a captured page.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawFrame {
    /// Identifies the loaded document. Changes when the frame loads another document.
    pub document: String,
    /// Address of the frame.
    #[serde(default)]
    pub url: String,
    /// Position of the parent frame in [`RawPage::frames`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<usize>,
    /// Browser number of the element that holds this frame, in the parent frame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<i64>,
    /// False when the browser did not let us read the frame.
    pub readable: bool,
    /// Accessibility tree. The first node is the root.
    #[serde(default)]
    pub ax: Vec<AxNode>,
    /// Page structure in document order.
    #[serde(default)]
    pub dom: Vec<DomNode>,
}

/// One node of the accessibility tree.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AxNode {
    /// Positions of the children in [`RawFrame::ax`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<usize>,
    /// Browser number of the matching page element.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element: Option<i64>,
    /// The browser considers the node unimportant.
    #[serde(default, skip_serializing_if = "is_false")]
    pub ignored: bool,
    /// Role as named by the browser.
    #[serde(default)]
    pub role: String,
    /// Accessible name or text.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// Current value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// Can receive keyboard focus.
    #[serde(default, skip_serializing_if = "is_false")]
    pub focusable: bool,
    /// Accepts typed text.
    #[serde(default, skip_serializing_if = "is_false")]
    pub editable: bool,
    /// A dialog that blocks the rest of the page.
    #[serde(default, skip_serializing_if = "is_false")]
    pub modal: bool,
    /// States that matter to an agent.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub states: Vec<NodeState>,
}

/// One node of the page structure.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DomNode {
    /// Browser number of the node.
    pub element: i64,
    /// Position of the parent in [`RawFrame::dom`]. Always smaller than the node's own position.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<usize>,
    /// Element name in capitals, or `#text`.
    pub tag: String,
    /// Text that is drawn on the page. Empty for everything except visible text.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// Drawn on the page, with a size.
    #[serde(default, skip_serializing_if = "is_false")]
    pub visible: bool,
    /// Flows inside a line of text instead of starting a new block.
    #[serde(default, skip_serializing_if = "is_false")]
    pub inline: bool,
    /// Reacts to a click.
    #[serde(default, skip_serializing_if = "is_false")]
    pub clickable: bool,
    /// Switched off by the page, together with everything inside it.
    #[serde(default, skip_serializing_if = "is_false")]
    pub inert: bool,
    /// Must be filled in. The accessibility tree does not say this for checkboxes.
    #[serde(default, skip_serializing_if = "is_false")]
    pub required: bool,
    /// Holds a password, code or card detail.
    #[serde(default, skip_serializing_if = "is_false")]
    pub sensitive: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// A useful item before it gets its identifier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// The item as shown. Its `id` is empty until [`crate::identity::IdTracker`] sets it.
    pub node: Node,
    /// Nesting level. Items inside another item follow it with a greater depth.
    pub depth: usize,
    /// Position of the frame in [`RawPage::frames`].
    pub frame: usize,
    /// Browser number of the element.
    pub element: Option<i64>,
    /// Text near the item, used to tell equal items apart.
    pub context: String,
}

/// Longest text used as the name of a custom control made from ordinary elements.
const MAX_CONTROL_TEXT: usize = 120;
const MAX_CONTEXT_TEXT: usize = 80;
/// Long enough for a product name, short enough to repeat on every line.
const MAX_SHOWN_CONTEXT: usize = 40;
const MAX_TEXT_NODES: usize = 2_000;
/// Frames nested deeper than this are reported but not read.
const MAX_FRAME_DEPTH: usize = 16;
/// Anything smaller is decoration or a tracking pixel.
pub(crate) const MIN_CANVAS_SIZE: f64 = 8.0;

impl RawFrame {
    /// Remove every value that belongs to a sensitive field, wherever the browser repeated it.
    ///
    /// Must run before the frame is stored, printed or processed.
    pub(crate) fn remove_secrets(&mut self) {
        // A parent always comes first, so one pass marks everything inside a sensitive field.
        let mut secret = vec![false; self.dom.len()];
        let mut elements = HashSet::new();
        for index in 0..self.dom.len() {
            let inherited = self.dom[index]
                .parent
                .is_some_and(|parent| parent < index && secret[parent]);
            secret[index] = inherited || self.dom[index].sensitive;
            if secret[index] {
                self.dom[index].text.clear();
                elements.insert(self.dom[index].element);
            }
        }

        let fields: HashSet<i64> = self
            .dom
            .iter()
            .filter(|node| node.sensitive)
            .map(|node| node.element)
            .collect();
        let mut stack: Vec<usize> = Vec::new();
        for node in &mut self.ax {
            let Some(element) = node.element else {
                continue;
            };
            if fields.contains(&element) {
                // Keep the label and the fact that something is filled in.
                if node.value.as_ref().is_some_and(|value| !value.is_empty()) {
                    node.value = Some(REDACTED.to_owned());
                }
                stack.extend(&node.children);
            } else if elements.contains(&element) {
                node.name.clear();
                node.value = None;
            }
        }
        // The browser also repeats the value in nodes that have no element of their own.
        let mut seen = HashSet::new();
        while let Some(index) = stack.pop() {
            if index >= self.ax.len() || !seen.insert(index) {
                continue;
            }
            let node = &mut self.ax[index];
            node.name.clear();
            node.value = None;
            stack.extend(&node.children);
        }
    }
}

/// Turn a captured page into useful items in page order.
#[must_use]
pub fn clean(page: &RawPage) -> Vec<Item> {
    let mut items = Vec::new();
    if !page.frames.is_empty() {
        let mut open = HashSet::new();
        clean_frame(page, 0, 0, &mut open, &mut items);
    }
    tell_apart(&mut items);
    items
}

/// Add nearby text to controls that would otherwise look the same.
fn tell_apart(items: &mut [Item]) {
    let mut groups: HashMap<(&str, &str), Vec<usize>> = HashMap::new();
    for (index, item) in items.iter().enumerate() {
        if item.node.interactive {
            let key = (item.node.role.as_str(), item.node.name.as_str());
            groups.entry(key).or_default().push(index);
        }
    }
    let mut contexts = Vec::new();
    for group in groups.into_values().filter(|group| group.len() > 1) {
        // The same text for all of them would cost tokens without helping.
        if group
            .iter()
            .any(|&index| items[index].context != items[group[0]].context)
        {
            contexts.extend(
                group
                    .into_iter()
                    .filter_map(|index| Some((index, shown_context(&items[index])?))),
            );
        }
    }
    for (index, context) in contexts {
        items[index].node.context = Some(context);
    }
}

/// The start of the text around an item, without the item's own name.
fn shown_context(item: &Item) -> Option<String> {
    let name = item.node.name.as_str();
    let text = item.context.as_str();
    let text = text.strip_suffix(name).unwrap_or(text);
    let text = text.strip_prefix(name).unwrap_or(text).trim();
    if text.is_empty() {
        return None;
    }
    let mut short: String = text.chars().take(MAX_SHOWN_CONTEXT).collect();
    if short.len() < text.len() {
        short.push('…');
    }
    Some(short)
}

/// Position of each element in the page structure.
type Places = HashMap<i64, usize>;

/// An accessibility node in reading order.
struct Flat {
    ax: usize,
    depth: usize,
    /// First position after everything inside this node.
    end: usize,
}

/// Put the tree in reading order without recursion, so a deeply nested page cannot overflow.
fn flatten(ax: &[AxNode]) -> Vec<Flat> {
    let mut flat: Vec<Flat> = Vec::with_capacity(ax.len());
    let mut seen = vec![false; ax.len()];
    let mut stack = vec![(0, 0)];
    while let Some((index, depth)) = stack.pop() {
        if index >= ax.len() || std::mem::replace(&mut seen[index], true) {
            continue;
        }
        flat.push(Flat {
            ax: index,
            depth,
            end: 0,
        });
        stack.extend(
            ax[index]
                .children
                .iter()
                .rev()
                .map(|&child| (child, depth + 1)),
        );
    }

    let mut open: Vec<usize> = Vec::new();
    for position in 0..flat.len() {
        while open
            .last()
            .is_some_and(|&last| flat[last].depth >= flat[position].depth)
        {
            let last = open.pop().unwrap_or_default();
            flat[last].end = position;
        }
        open.push(position);
    }
    for last in open {
        flat[last].end = flat.len();
    }
    flat
}

/// Something found in one frame, with its place in the page structure.
struct Found {
    item: Item,
    dom: Option<usize>,
    /// For text: the block it belongs to, so pieces of one paragraph can be joined.
    block: Option<usize>,
    /// For text: the surrounding item.
    parent: Option<usize>,
    child_frame: Option<usize>,
}

/// What surrounds the current position. Each level repeats what it inherits, so that looking
/// something up never walks through all levels of a deeply nested page.
#[derive(Clone, Copy, Default)]
struct Open {
    end: usize,
    found: Option<usize>,
    /// The nearest list of choices, as a position in the found items.
    list: Option<usize>,
    in_dialog: bool,
    in_label: bool,
    /// Position in the collected context texts.
    context: Option<usize>,
}

#[allow(clippy::too_many_lines)]
fn clean_frame(
    page: &RawPage,
    number: usize,
    base: usize,
    open_frames: &mut HashSet<usize>,
    items: &mut Vec<Item>,
) {
    let frame = &page.frames[number];
    open_frames.insert(number);
    let flat = flatten(&frame.ax);
    let places: Places = frame
        .dom
        .iter()
        .enumerate()
        .map(|(index, node)| (node.element, index))
        .collect();
    let dom_of = |node: &AxNode| {
        node.element
            .and_then(|element| places.get(&element).copied())
    };

    // How many controls come before each position. Two lookups count the controls inside a node.
    let mut controls_before = Vec::with_capacity(flat.len() + 1);
    controls_before.push(0_usize);
    let mut control_names = HashSet::new();
    for entry in &flat {
        let node = &frame.ax[entry.ax];
        let control = !node.ignored && is_control(node);
        if control {
            control_names.insert(tidy(&node.name));
        }
        controls_before.push(controls_before[controls_before.len() - 1] + usize::from(control));
    }

    // Behind a blocking dialog the browser hides the page on purpose.
    let blocked = flat
        .iter()
        .any(|entry| frame.ax[entry.ax].modal && !frame.ax[entry.ax].ignored);

    let mut found: Vec<Found> = Vec::new();
    let mut open: Vec<Open> = Vec::new();
    let mut contexts: Vec<String> = Vec::new();
    let mut last_heading = String::new();
    let mut position = 0;
    while position < flat.len() {
        let entry = &flat[position];
        let node = &frame.ax[entry.ax];
        while open.last().is_some_and(|outer| outer.end <= position) {
            open.pop();
        }
        let outer = open.last().copied().unwrap_or_default();
        let (surrounding, in_dialog, in_label) = (outer.found, outer.in_dialog, outer.in_label);
        let context = outer
            .context
            .map_or_else(|| last_heading.clone(), |index| contexts[index].clone());
        let dom = dom_of(node);
        let name = tidy(&node.name);
        let role = node.role.as_str();
        let mut next = position + 1;

        let make = |role: &str, name: String, interactive: bool, priority| Item {
            node: Node {
                id: String::new(),
                role: role.to_owned(),
                name,
                value: None,
                interactive,
                priority,
                sensitive: false,
                states: node.states.clone(),
                context: None,
            },
            depth: base + entry.depth,
            frame: number,
            element: node.element,
            context: context.clone(),
        };
        let mut item = None;
        let mut child_frame = None;

        if role == "InlineTextBox" || role == "LineBreak" {
            // Repeats the text of its parent.
        } else if !node.ignored && role == "StaticText" {
            let block = dom.map(|index| block_of(&frame.dom, index));
            let repeated = surrounding
                .is_some_and(|outer: usize| found[outer].item.node.name.contains(name.as_str()))
                || (in_label && control_names.contains(&name));
            let joins = found.last().is_some_and(|last| {
                last.item.node.role == "text"
                    && last.block.is_some()
                    && last.block == block
                    && last.parent == surrounding
            });
            if name.is_empty() {
                // A space between two words of one paragraph still separates them.
                if joins && let Some(last) = found.last_mut() {
                    last.item.node.name.push(' ');
                }
            } else if joins && let Some(last) = found.last_mut() {
                last.item.node.name.push_str(&node.name);
            } else if !repeated {
                let priority = in_dialog.then_some(NodePriority::Heading);
                // Kept untidied until the end, so that joined pieces keep their spaces.
                let text = make("text", node.name.clone(), false, priority);
                found.push(Found {
                    item: text,
                    dom,
                    block,
                    parent: surrounding,
                    child_frame: None,
                });
            }
        } else if role == "Iframe" || role == "IframePresentational" {
            child_frame = page
                .frames
                .iter()
                .position(|child| child.parent == Some(number) && child.owner == node.element);
            let readable = child_frame.is_some_and(|child| {
                page.frames[child].readable
                    && !open_frames.contains(&child)
                    && open_frames.len() < MAX_FRAME_DEPTH
            });
            let address = child_frame.map(|child| site_of(&page.frames[child].url));
            item = Some(if readable {
                let label = match address {
                    Some(site) if name.is_empty() => site,
                    Some(site) if !site.is_empty() => format!("{name} ({site})"),
                    _ => name,
                };
                make("frame", label, false, None)
            } else {
                child_frame = None;
                let site = address.unwrap_or_default();
                make(
                    "unreadable",
                    format!("frame {site}").trim().to_owned(),
                    false,
                    None,
                )
            });
        } else if !node.ignored && is_control(node) {
            let mut control = make(&role_name(role), name, true, None);
            control.node.sensitive = dom.is_some_and(|index| frame.dom[index].sensitive);
            if dom.is_some_and(|index| frame.dom[index].required) {
                control.node.states.push(NodeState::Required);
            }
            // One fixed order, because browsers list states in any order.
            control.node.states.sort_unstable();
            control.node.states.dedup();
            control.node.value = node
                .value
                .as_deref()
                .map(|value| {
                    if node.editable {
                        value.to_owned()
                    } else {
                        tidy(value)
                    }
                })
                .filter(|value| !value.is_empty() && *value != control.node.name);
            if role == "option"
                && outer
                    .list
                    .is_some_and(|list| !is_open_list(&found[list].item.node))
            {
                // Choices of a closed list are information. The list itself is the control.
                control.node.interactive = false;
            }
            if in_dialog {
                control.node.priority = Some(NodePriority::Dialog);
            }
            // What is inside only repeats the value, or is a part such as the day of a date.
            if node.editable || matches!(role, "Date" | "DateTime" | "InputTime" | "ColorWell") {
                next = entry.end;
            }
            item = Some(control);
        } else if let Some(custom) = dom
            .filter(|&index| {
                is_custom_control(&frame.dom, index)
                    || (!node.ignored && node.focusable && !is_landmark(role))
            })
            .filter(|_| !is_message(role))
            .filter(|_| role != "RootWebArea" && !(blocked && node.ignored && !in_dialog))
            .filter(|_| controls_before[entry.end] == controls_before[position + 1])
        {
            let text = if name.is_empty() {
                text_inside(frame, &places, &flat[position..entry.end], MAX_CONTROL_TEXT)
            } else {
                Some(name)
            };
            let big_enough = frame.dom[custom].visible;
            if let Some(text) = text.filter(|text| !text.is_empty() || big_enough) {
                let priority = in_dialog.then_some(NodePriority::Dialog);
                item = Some(make("clickable", text, true, priority));
                next = entry.end;
            } else {
                // A large clickable area: keep its text readable and say that it can be clicked.
                item = big_enough.then(|| make("clickable", String::new(), true, None));
            }
        } else if node.ignored || role == "RootWebArea" {
            // Nothing to show, but the children may matter.
        } else if matches!(role, "alert" | "status" | "log" | "timer") {
            // Short messages matter as a whole, so their text becomes the name.
            let quiet = controls_before[entry.end] == controls_before[position];
            let text = text_inside(
                frame,
                &places,
                &flat[position..entry.end],
                MAX_CONTROL_TEXT * 4,
            );
            if let Some(text) = text.filter(|text| quiet && !text.is_empty()) {
                item = Some(make(role, text, false, Some(NodePriority::Dialog)));
                next = entry.end;
            } else if !name.is_empty() || entry.end > position + 1 {
                item = Some(make(role, name, false, Some(NodePriority::Dialog)));
            }
        } else if matches!(role, "dialog" | "alertdialog") {
            item = Some(make(role, name, false, None));
        } else if role == "heading" {
            if !name.is_empty() {
                last_heading.clone_from(&name);
                item = Some(make(role, name, false, None));
            }
        } else if matches!(role, "progressbar" | "meter" | "ProgressIndicator") {
            let mut bar = make(&role_name(role), name, false, None);
            bar.node.value = node.value.clone();
            item = Some(bar);
        } else if !name.is_empty() && !named_by_content(role) {
            let repeated = surrounding
                .is_some_and(|outer: usize| found[outer].item.node.name.contains(name.as_str()));
            if !repeated {
                item = Some(make(&role_name(role), name, false, None));
            }
        }

        let shown = item.map(|item| {
            found.push(Found {
                item,
                dom,
                block: None,
                parent: surrounding,
                child_frame,
            });
            found.len() - 1
        });
        if next == position + 1 && entry.end > next {
            let mut inner = Open {
                end: entry.end,
                found: shown.or(outer.found),
                in_dialog: in_dialog || matches!(role, "dialog" | "alertdialog"),
                in_label: in_label || role == "LabelText",
                ..outer
            };
            if let Some(shown) = shown
                && matches!(found[shown].item.node.role.as_str(), "combobox" | "listbox")
            {
                inner.list = Some(shown);
            }
            if matches!(role, "row" | "listitem" | "article" | "gridcell") {
                inner.context = Some(contexts.len());
                contexts.push(text_start(
                    frame,
                    &places,
                    &flat[position..entry.end],
                    MAX_CONTEXT_TEXT,
                ));
            }
            open.push(inner);
        }
        position = next;
    }

    let additions = missing_from_tree(frame, number, base, &flat, &places, &found, blocked);
    place(page, found, additions, open_frames, items);
    open_frames.remove(&number);
}

/// Visible things that the accessibility tree left out: text and canvases.
fn missing_from_tree(
    frame: &RawFrame,
    number: usize,
    base: usize,
    flat: &[Flat],
    places: &Places,
    found: &[Found],
    blocked: bool,
) -> Vec<Found> {
    let known: HashSet<usize> = flat
        .iter()
        .filter_map(|entry| frame.ax[entry.ax].element)
        .filter_map(|element| places.get(&element).copied())
        .collect();
    let shown: HashMap<usize, usize> = found
        .iter()
        .enumerate()
        .filter_map(|(index, found)| Some((found.dom?, index)))
        .collect();
    // What surrounds each node, found in one pass because parents come first.
    let mut skipped = vec![false; frame.dom.len()];
    let mut outer: Vec<Option<usize>> = vec![None; frame.dom.len()];
    let mut additions: Vec<Found> = Vec::new();
    for (index, node) in frame.dom.iter().enumerate() {
        if let Some(parent) = node.parent.filter(|&parent| parent < index) {
            skipped[index] = skipped[parent];
            outer[index] = shown.get(&parent).copied().or(outer[parent]);
        }
        skipped[index] |= node.inert
            || node.sensitive
            || matches!(
                node.tag.as_str(),
                "INPUT" | "TEXTAREA" | "SELECT" | "SCRIPT" | "STYLE" | "NOSCRIPT" | "TITLE"
            );
        if skipped[index] || !node.visible || known.contains(&index) {
            continue;
        }

        let make = |role: &str, name: String| Found {
            item: Item {
                node: Node {
                    id: String::new(),
                    role: role.to_owned(),
                    name,
                    value: None,
                    interactive: false,
                    priority: None,
                    sensitive: false,
                    states: Vec::new(),
                    context: None,
                },
                depth: outer[index].map_or(base + 1, |outer| found[outer].item.depth + 1),
                frame: number,
                element: Some(node.element),
                context: String::new(),
            },
            dom: Some(index),
            block: None,
            parent: outer[index],
            child_frame: None,
        };
        if node.tag == "CANVAS" {
            additions.push(make("unreadable", "canvas".to_owned()));
        } else if node.tag == "#text" && !blocked {
            let block = Some(block_of(&frame.dom, index));
            if let Some(last) = additions
                .last_mut()
                .filter(|last| last.item.node.role == "text" && last.block == block)
            {
                last.item.node.name.push_str(&node.text);
                continue;
            }
            let text = tidy(&node.text);
            let repeated = outer[index]
                .is_some_and(|outer| found[outer].item.node.name.contains(text.as_str()));
            // Symbols without letters are usually decoration hidden on purpose.
            if text.chars().any(char::is_alphanumeric) && !repeated {
                let mut text = make("text", node.text.clone());
                text.block = block;
                additions.push(text);
            }
        }
    }
    additions
}

/// Combine both lists in page order and add the content of embedded frames.
fn place(
    page: &RawPage,
    found: Vec<Found>,
    additions: Vec<Found>,
    open_frames: &mut HashSet<usize>,
    items: &mut Vec<Item>,
) {
    // For each place in the page structure, the position of the item found there.
    let order: BTreeMap<usize, usize> = found
        .iter()
        .enumerate()
        .filter_map(|(index, found)| Some((found.dom?, index)))
        .collect();
    let mut after: BTreeMap<Option<usize>, Vec<Found>> = BTreeMap::new();
    for addition in additions {
        let before = addition
            .dom
            .and_then(|dom| order.range(..dom).next_back())
            .map(|(_, &index)| index);
        after.entry(before).or_default().push(addition);
    }

    let mut add = |found: Found, items: &mut Vec<Item>| {
        let mut item = found.item;
        item.node.name = tidy(&item.node.name);
        let depth = item.depth;
        let label = item.node.name.clone();
        items.push(item);
        if let Some(child) = found.child_frame {
            let start = items.len();
            clean_frame(page, child, depth + 1, open_frames, items);
            // Without closer text, the frame itself tells equal buttons apart.
            for inner in &mut items[start..] {
                if inner.context.is_empty() {
                    inner.context.clone_from(&label);
                }
            }
        }
    };
    for first in after.remove(&None).unwrap_or_default() {
        add(first, items);
    }
    for (index, entry) in found.into_iter().enumerate() {
        add(entry, items);
        for addition in after.remove(&Some(index)).unwrap_or_default() {
            add(addition, items);
        }
    }
}

fn is_control(node: &AxNode) -> bool {
    matches!(
        node.role.as_str(),
        "button"
            | "link"
            | "textbox"
            | "searchbox"
            | "combobox"
            | "listbox"
            | "checkbox"
            | "radio"
            | "switch"
            | "slider"
            | "spinbutton"
            | "menuitem"
            | "menuitemcheckbox"
            | "menuitemradio"
            | "tab"
            | "option"
            | "treeitem"
            | "scrollbar"
            | "DisclosureTriangle"
            | "DisclosureTriangleGrouped"
            | "PopUpButton"
            | "ColorWell"
            | "Date"
            | "DateTime"
            | "InputTime"
            | "TextField"
    )
}

/// Parts that say something themselves. Pages often give them the focus or a click handler, for
/// example to close a dialog, but they are not buttons.
fn is_message(role: &str) -> bool {
    matches!(
        role,
        "dialog" | "alertdialog" | "alert" | "status" | "log" | "timer"
    )
}

/// Parts that pages focus only to move a screen reader there.
fn is_landmark(role: &str) -> bool {
    matches!(
        role,
        "heading" | "main" | "region" | "navigation" | "banner" | "form" | "article" | "document"
    )
}

/// Ordinary elements that a page turned into a button.
fn is_custom_control(dom: &[DomNode], index: usize) -> bool {
    let node = &dom[index];
    node.clickable
        && !node.inert
        && !matches!(
            node.tag.as_str(),
            "HTML"
                | "BODY"
                | "LABEL"
                | "#document"
                | "#text"
                | "FORM"
                | "INPUT"
                | "SELECT"
                | "OPTION"
                | "TEXTAREA"
        )
}

fn is_open_list(list: &Node) -> bool {
    list.role == "listbox" || list.states.contains(&NodeState::Expanded)
}

/// Roles whose name only repeats the text inside them.
fn named_by_content(role: &str) -> bool {
    matches!(
        role,
        "cell"
            | "gridcell"
            | "columnheader"
            | "rowheader"
            | "row"
            | "listitem"
            | "paragraph"
            | "LabelText"
            | "caption"
            | "Legend"
            | "MenuListPopup"
            | "ListMarker"
            | "tooltip"
            | "term"
            | "definition"
    )
}

/// Browser roles are mostly web roles. A few internal names are made readable.
fn role_name(role: &str) -> String {
    match role {
        "DisclosureTriangle" | "DisclosureTriangleGrouped" => "disclosure".to_owned(),
        "PopUpButton" => "combobox".to_owned(),
        "ColorWell" => "color".to_owned(),
        "InputTime" => "time".to_owned(),
        "TextField" => "textbox".to_owned(),
        "ProgressIndicator" => "progressbar".to_owned(),
        "img" => "image".to_owned(),
        "generic" => "group".to_owned(),
        // Roles come from the browser, but never let one break the line format.
        other => other
            .chars()
            .filter(|character| character.is_ascii_alphanumeric() || *character == '-')
            .collect::<String>()
            .to_ascii_lowercase(),
    }
}

/// The nearest surrounding element that starts its own block of text.
fn block_of(dom: &[DomNode], mut index: usize) -> usize {
    while let Some(parent) = dom[index].parent.filter(|&parent| parent < index) {
        index = parent;
        if !dom[index].inline {
            break;
        }
    }
    index
}

/// All text inside a node, or `None` when it is longer than `limit` characters.
fn text_inside(frame: &RawFrame, places: &Places, flat: &[Flat], limit: usize) -> Option<String> {
    let text = collect_text(frame, places, flat, limit);
    (text.chars().count() <= limit).then_some(text)
}

fn text_start(frame: &RawFrame, places: &Places, flat: &[Flat], limit: usize) -> String {
    collect_text(frame, places, flat, limit)
        .chars()
        .take(limit)
        .collect()
}

/// Text inside a node. Stops early once it is clearly longer than `limit`, and looks at a limited
/// number of nodes because nested elements can each ask for the same text.
fn collect_text(frame: &RawFrame, places: &Places, flat: &[Flat], limit: usize) -> String {
    let mut text = String::new();
    let mut block = None;
    for entry in flat.iter().take(MAX_TEXT_NODES) {
        let node = &frame.ax[entry.ax];
        if node.ignored || !matches!(node.role.as_str(), "StaticText" | "image" | "img") {
            continue;
        }
        // Two cells of a row are different blocks. Without the page structure, every piece is.
        let here = node
            .element
            .and_then(|element| places.get(&element))
            .map_or(entry.ax, |&index| block_of(&frame.dom, index));
        if block.is_some_and(|block| block != here) || node.role != "StaticText" {
            text.push(' ');
        }
        block = Some(here);
        text.push_str(&node.name);
        if text.len() > limit * 8 {
            break;
        }
    }
    tidy(&text)
}

/// Replace every run of white space with one space.
pub(crate) fn tidy(text: &str) -> String {
    let mut tidied = String::with_capacity(text.len());
    for word in text.split_whitespace() {
        if !tidied.is_empty() {
            tidied.push(' ');
        }
        tidied.push_str(word);
    }
    tidied
}

/// Scheme, host and port of an address, without user names, paths or query values.
fn site_of(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return String::new();
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = host.rsplit('@').next().unwrap_or_default();
    format!("{scheme}://{host}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ax(role: &str, name: &str, element: i64, children: &[usize]) -> AxNode {
        AxNode {
            children: children.to_vec(),
            element: Some(element),
            role: role.to_owned(),
            name: name.to_owned(),
            ..AxNode::default()
        }
    }

    fn dom(tag: &str, element: i64, parent: Option<usize>) -> DomNode {
        DomNode {
            element,
            parent,
            tag: tag.to_owned(),
            visible: true,
            ..DomNode::default()
        }
    }

    fn page(ax: Vec<AxNode>, dom: Vec<DomNode>) -> RawPage {
        RawPage {
            frames: vec![RawFrame {
                readable: true,
                ax,
                dom,
                ..RawFrame::default()
            }],
            ..RawPage::default()
        }
    }

    fn lines(page: &RawPage) -> Vec<String> {
        clean(page)
            .iter()
            .map(|item| format!("{} {}", item.node.role, item.node.name))
            .collect()
    }

    #[test]
    fn secrets_are_removed_everywhere_the_browser_repeats_them() {
        let mut field = ax("textbox", "Password", 2, &[2]);
        field.value = Some("hunter2".to_owned());
        let mut copy = ax("StaticText", "hunter2", 4, &[3]);
        copy.value = Some("hunter2".to_owned());
        let mut without_element = ax("InlineTextBox", "hunter2", 0, &[]);
        without_element.element = None;
        let mut input = dom("INPUT", 2, Some(0));
        input.sensitive = true;
        let mut drawn = dom("#text", 4, Some(1));
        drawn.text = "hunter2".to_owned();

        let mut page = page(
            vec![ax("RootWebArea", "", 1, &[1]), field, copy, without_element],
            vec![dom("BODY", 1, None), input, drawn],
        );
        page.frames[0].remove_secrets();

        assert!(!serde_json::to_string(&page).unwrap().contains("hunter2"));
        let items = clean(&page);
        assert_eq!(items.len(), 1);
        assert!(items[0].node.sensitive);
        assert_eq!(items[0].node.value.as_deref(), Some(REDACTED));
    }

    #[test]
    fn repeated_text_is_dropped_and_one_paragraph_is_joined() {
        let mut bold = dom("B", 5, Some(3));
        bold.inline = true;
        let page = page(
            vec![
                ax("RootWebArea", "", 1, &[1, 3]),
                ax("button", "Save", 2, &[2]),
                ax("StaticText", "Save", 3, &[]),
                ax("paragraph", "", 4, &[4, 5]),
                ax("StaticText", "Pay ", 6, &[]),
                ax("StaticText", "now", 7, &[]),
            ],
            vec![
                dom("BODY", 1, None),
                dom("BUTTON", 2, Some(0)),
                dom("#text", 3, Some(1)),
                dom("P", 4, Some(0)),
                bold,
                dom("#text", 6, Some(3)),
                dom("#text", 7, Some(4)),
            ],
        );
        assert_eq!(lines(&page), ["button Save", "text Pay now"]);
    }

    #[test]
    fn a_blocking_dialog_hides_controls_behind_it() {
        let mut hidden = ax("none", "", 2, &[]);
        hidden.ignored = true;
        let mut dialog = ax("dialog", "Sure?", 3, &[3]);
        dialog.modal = true;
        let mut inside = ax("none", "", 4, &[4]);
        inside.ignored = true;
        let mut custom = [dom("DIV", 2, Some(0)), dom("DIV", 4, Some(2))];
        custom.iter_mut().for_each(|node| node.clickable = true);
        let [behind, in_front] = custom;

        let page = page(
            vec![
                ax("RootWebArea", "", 1, &[1, 2]),
                hidden,
                dialog,
                inside,
                ax("StaticText", "Yes", 5, &[]),
            ],
            vec![
                dom("BODY", 1, None),
                behind,
                dom("DIALOG", 3, Some(0)),
                in_front,
                dom("#text", 5, Some(3)),
            ],
        );
        assert_eq!(lines(&page), ["dialog Sure?", "clickable Yes"]);
    }

    #[test]
    fn cells_of_a_row_are_not_joined() {
        let page = page(
            vec![
                ax("RootWebArea", "", 1, &[1]),
                ax("row", "", 2, &[2, 4, 6]),
                ax("cell", "", 3, &[3]),
                ax("StaticText", "Pen 1", 4, &[]),
                ax("cell", "", 5, &[5]),
                ax("StaticText", "50 birr", 6, &[]),
                ax("button", "Add", 7, &[]),
            ],
            vec![
                dom("BODY", 1, None),
                dom("TR", 2, Some(0)),
                dom("TD", 3, Some(1)),
                dom("#text", 4, Some(2)),
                dom("TD", 5, Some(1)),
                dom("#text", 6, Some(4)),
                dom("BUTTON", 7, Some(1)),
            ],
        );
        assert_eq!(clean(&page).pop().unwrap().context, "Pen 1 50 birr");
    }

    #[test]
    fn equal_buttons_show_what_they_belong_to() {
        let mut nodes = vec![ax("RootWebArea", "", 1, &[1, 4, 7])];
        for (row, product) in ["Notebook 1", "Pen 2"].into_iter().enumerate() {
            let first = i64::try_from(row * 3 + 2).unwrap();
            nodes.push(ax("row", "", first, &[row * 3 + 2, row * 3 + 3]));
            nodes.push(ax("StaticText", product, first + 1, &[]));
            nodes.push(ax("button", "Add", first + 2, &[row + 8]));
        }
        nodes.push(ax("button", "Checkout", 8, &[]));
        nodes.push(ax("StaticText", "Add", 9, &[]));
        nodes.push(ax("StaticText", "Add", 10, &[]));
        let contexts: Vec<Option<String>> = clean(&page(nodes, Vec::new()))
            .into_iter()
            .filter(|item| item.node.interactive)
            .map(|item| item.node.context)
            .collect();
        let shown = |text: &str| Some(text.to_owned());
        assert_eq!(contexts, [shown("Notebook 1"), shown("Pen 2"), None]);
    }

    #[test]
    fn equal_buttons_in_frames_show_their_frame() {
        let mut page = page(
            vec![
                ax("RootWebArea", "", 1, &[1, 2]),
                ax("Iframe", "Card", 2, &[]),
                ax("Iframe", "Bank", 3, &[]),
            ],
            vec![
                dom("BODY", 1, None),
                dom("IFRAME", 2, Some(0)),
                dom("IFRAME", 3, Some(0)),
            ],
        );
        for owner in [2, 3] {
            page.frames.push(RawFrame {
                parent: Some(0),
                owner: Some(owner),
                readable: true,
                ax: vec![ax("RootWebArea", "", 1, &[1]), ax("button", "Pay", 2, &[])],
                ..RawFrame::default()
            });
        }
        let contexts: Vec<Option<String>> = clean(&page)
            .into_iter()
            .filter(|item| item.node.interactive)
            .map(|item| item.node.context)
            .collect();
        assert_eq!(contexts, [Some("Card".to_owned()), Some("Bank".to_owned())]);
    }

    #[test]
    fn a_focused_dialog_is_not_a_button() {
        let mut dialog = ax("dialog", "Session expired", 2, &[2]);
        dialog.focusable = true;
        let mut heading = ax("heading", "Results", 4, &[]);
        heading.focusable = true;
        let page = page(
            vec![
                ax("RootWebArea", "", 1, &[1, 3]),
                dialog,
                ax("StaticText", "Sign in again", 3, &[]),
                heading,
            ],
            vec![
                dom("BODY", 1, None),
                dom("DIALOG", 2, Some(0)),
                dom("#text", 3, Some(1)),
                dom("H1", 4, Some(0)),
            ],
        );
        assert_eq!(
            lines(&page),
            [
                "dialog Session expired",
                "text Sign in again",
                "heading Results"
            ]
        );
    }

    #[test]
    fn unreadable_parts_are_reported() {
        let page = page(
            vec![
                ax("RootWebArea", "", 1, &[1]),
                ax("Iframe", "Advert", 2, &[]),
            ],
            vec![
                dom("BODY", 1, None),
                dom("IFRAME", 2, Some(0)),
                dom("CANVAS", 3, Some(0)),
            ],
        );
        assert_eq!(lines(&page), ["unreadable frame", "unreadable canvas"]);
    }

    #[test]
    fn deep_and_broken_trees_do_not_crash() {
        let depth = 200_000;
        let mut deep: Vec<AxNode> = (0..depth)
            .map(|index| ax("group", "", index, &[usize::try_from(index).unwrap() + 1]))
            .collect();
        deep.push(ax("button", "Bottom", depth, &[]));
        assert_eq!(lines(&page(deep, Vec::new())), ["button Bottom"]);

        // A loop, a missing child and a frame that contains itself.
        let mut broken = page(
            vec![
                ax("RootWebArea", "", 1, &[1, 99]),
                ax("Iframe", "", 2, &[0, 1]),
            ],
            vec![dom("BODY", 1, Some(5))],
        );
        broken.frames[0].parent = Some(0);
        broken.frames[0].owner = Some(2);
        assert_eq!(lines(&broken), ["unreadable frame"]);
        assert!(clean(&RawPage::default()).is_empty());
    }
}
