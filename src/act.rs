//! Mouse and keyboard actions, sent the same way as a person's input.

use std::time::Duration;

use serde_json::{Value, json};

use crate::browser::{Browser, Page};
use crate::error::{Error, Result};

const LIMIT: Duration = Duration::from_secs(10);

/// An element on a page.
#[derive(Debug, Clone)]
pub(crate) struct Element {
    /// Session of the frame that contains it.
    pub(crate) session: String,
    /// Browser identifier of that frame.
    pub(crate) frame: String,
    /// Browser number of the element.
    pub(crate) node: i64,
}

/// Why an element could not be used. Nothing was done to the page.
#[derive(Debug)]
pub(crate) enum Obstacle {
    /// The element no longer exists. A rebuilt page may have a new one.
    Replaced,
    NotVisible,
    /// Another element is on top. Its browser number, when it is in the same frame.
    Covered(Option<i64>),
    /// Something the caller cannot fix by looking again.
    Problem(Error),
}

impl From<Error> for Obstacle {
    fn from(error: Error) -> Self {
        // The browser refuses commands for elements that are gone.
        if error.code() == "browser_refused" {
            Self::Replaced
        } else {
            Self::Problem(error)
        }
    }
}

type Attempt<T> = std::result::Result<T, Obstacle>;

/// What a form would do when it is submitted.
#[derive(Debug, Default)]
pub(crate) struct Submit {
    /// Name of its submit button.
    pub(crate) button: String,
    /// Complete address that receives the data. Empty when the element submits nothing.
    pub(crate) address: String,
}

/// True when the hit element belongs to the target: inside it, or inside its label.
const HITS: &str = r"function (hit) {
  const up = node => node.assignedSlot || node.parentNode || node.host;
  for (let node = hit; node; node = up(node)) {
    if (node === this || (node.localName === 'label' && node.control === this)) return true;
  }
  return false;
}";

/// The label of a control that is itself invisible, like many styled checkboxes.
const LABEL: &str = r"function () { return (this.labels && this.labels[0]) || null; }";

/// Start to notice scrolling, of the page or of any part of it.
const WATCH_SCROLL: &str = "globalThis.scrolled = new Promise(done =>
  addEventListener('scroll', () => done(true), {capture: true, once: true, passive: true})); 0";

/// Wait until something has scrolled, but not for long.
const SCROLLED: &str =
    "Promise.race([scrolled, new Promise(done => setTimeout(done, 400, false))])";

/// Select the whole content, so that typing replaces it. Returns how the field must be filled.
const SELECT_ALL: &str = r"function () {
  if (this.isContentEditable) {
    getSelection().selectAllChildren(this);
    return 'type';
  }
  if (!('value' in this)) return 'none';
  if (['checkbox', 'radio', 'file', 'button', 'submit', 'reset', 'image'].includes(this.type)) {
    return 'none';
  }
  if (['date', 'time', 'month', 'week', 'datetime-local', 'color', 'range'].includes(this.type)) {
    return 'set';
  }
  this.select();
  return 'type';
}";

/// For date, color and range fields, which have no text to type into.
const SET_VALUE: &str = r"function (value) {
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(this, value);
  this.dispatchEvent(new Event('input', {bubbles: true, composed: true}));
  this.dispatchEvent(new Event('change', {bubbles: true}));
}";

/// Compare the content without spaces and punctuation, which pages often add while typing.
const HOLDS: &str = r"function (value) {
  const plain = text => String(text).replace(/[\s\p{P}\p{S}]/gu, '').toLowerCase();
  const has = this.isContentEditable ? this.innerText : this.value;
  return has === value || plain(has) === plain(value) && (plain(value) !== '' || has === '');
}";

const CHOOSE: &str = r"function (wanted) {
  if (this.localName !== 'select') return 'none';
  const tidy = text => text.replace(/\s+/g, ' ').trim();
  const fits = [...this.options].filter(option => tidy(option.label) === wanted);
  const option = fits[0] || [...this.options].find(option => option.value === wanted);
  if (!option) return 'missing';
  if (option.disabled || option.parentNode.disabled) return 'disabled';
  this.focus();
  if (!this.multiple) this.selectedIndex = option.index; else option.selected = true;
  this.dispatchEvent(new Event('input', {bubbles: true, composed: true}));
  this.dispatchEvent(new Event('change', {bubbles: true}));
  return 'done';
}";

const FOCUSED: &str = "(() => {
  let node = document.activeElement;
  for (;;) {
    const inner = (node && node.shadowRoot && node.shadowRoot.activeElement)
      || (node && node.localName === 'iframe' && node.contentDocument
          && node.contentDocument.activeElement);
    if (!inner) return node === document.body ? null : node;
    node = inner;
  }
})()";

const PARENT: &str =
    "function () { return this.assignedSlot || this.parentElement || this.getRootNode().host; }";

const TEXT: &str =
    r"function () { return (this.innerText || '').replace(/\s+/g, ' ').trim().slice(0, 60); }";

/// What a click on, or Enter in, this element would submit.
const SUBMIT: &str = r"function (enter) {
  const button = this.closest('button, input');
  const form = (button || this).form || this.closest('form');
  if (!form) return null;
  const sends = b => b && b.form === form && (b.type === 'submit' || b.type === 'image');
  const used = enter ? [...form.elements].find(sends) : (sends(button) ? button : null);
  if (!used && !enter) return null;
  const address = (used && used.hasAttribute('formaction')) ? used.formAction
    : new URL(form.getAttribute('action') || '', document.baseURI).href;
  return {button: used ? (used.innerText || used.value || '') : '', address};
}";

impl Browser {
    /// Run one of our functions on an element, in our own script world.
    fn on_element(&mut self, element: &Element, function: &str, args: &[Value]) -> Result<Value> {
        let object = self.object(element, element.node)?;
        let args: Vec<Value> = args.iter().map(|value| json!({"value": value})).collect();
        self.run_function(element, &object, function, &args, true)
            .map(|mut answer| answer["result"]["value"].take())
    }

    fn object(&mut self, element: &Element, node: i64) -> Result<String> {
        let world = self.world(&element.session, &element.frame)?;
        let answer = self.call(
            Some(&element.session),
            "DOM.resolveNode",
            json!({"backendNodeId": node, "executionContextId": world}),
            LIMIT,
        )?;
        Ok(answer["object"]["objectId"]
            .as_str()
            .unwrap_or_default()
            .to_owned())
    }

    fn run_function(
        &mut self,
        element: &Element,
        object: &str,
        function: &str,
        args: &[Value],
        by_value: bool,
    ) -> Result<Value> {
        self.call(
            Some(&element.session),
            "Runtime.callFunctionOn",
            json!({
                "objectId": object,
                "functionDeclaration": function,
                "arguments": args,
                "returnByValue": by_value,
                "userGesture": true,
            }),
            LIMIT,
        )
    }

    /// Bring an element onto the screen, move the mouse to it and check that it can be reached.
    /// Returns the point in the coordinates of the page.
    pub(crate) fn point_at(&mut self, page: &Page, element: &Element) -> Attempt<(f64, f64)> {
        let mut shown = element.clone();
        if self.middle(&shown)?.is_none() {
            let object = self.object(element, element.node)?;
            let label = self.run_function(element, &object, LABEL, &[], false)?;
            let Some(label) = label["result"]["objectId"].as_str() else {
                return Err(Obstacle::NotVisible);
            };
            let described = self.call(
                Some(&element.session),
                "DOM.describeNode",
                json!({"objectId": label}),
                LIMIT,
            )?;
            shown.node = described["node"]["backendNodeId"]
                .as_i64()
                .unwrap_or_default();
        }

        // The mouse first: a menu that opens under it must be noticed before the click.
        self.scroll_to(&shown)?;
        let (point, _) = self.place(page, &shown)?;
        self.mouse(page, "mouseMoved", point, json!({}))?;
        self.connection()?.pump_for(Duration::from_millis(20))?;
        let (point, levels) = self.place(page, &shown)?;

        // In every frame on the way, the right thing must be on top.
        for (level, (x, y)) in levels {
            // This command counts from the top of the document, not of the screen.
            let metrics = self.call(
                Some(&level.session),
                "Page.getLayoutMetrics",
                json!({}),
                LIMIT,
            )?;
            let scrolled = |side: &str| {
                metrics["cssLayoutViewport"][side]
                    .as_f64()
                    .unwrap_or_default()
            };
            let hit = self.call(
                Some(&level.session),
                "DOM.getNodeForLocation",
                json!({
                    "x": (x + scrolled("pageX")) as i64,
                    "y": (y + scrolled("pageY")) as i64,
                    "includeUserAgentShadowDOM": false,
                }),
                LIMIT,
            );
            let hit = match hit {
                Ok(hit) => hit["backendNodeId"].as_i64().unwrap_or_default(),
                // Nothing is there: the point is outside the visible area.
                Err(problem) if problem.code() == "browser_refused" => {
                    return Err(Obstacle::NotVisible);
                }
                Err(problem) => return Err(problem.into()),
            };
            if hit == level.node {
                continue;
            }
            let target = if level.node == shown.node {
                element
            } else {
                &level
            };
            let object = self.object(target, target.node)?;
            // An element of another frame in the same session cannot be passed to our function.
            let reached = match self.object(target, hit) {
                Ok(hit) => {
                    let arg = [json!({"objectId": hit})];
                    self.run_function(target, &object, HITS, &arg, true)?["result"]["value"] == true
                }
                Err(problem) if problem.code() == "browser_refused" => false,
                Err(problem) => return Err(problem.into()),
            };
            if !reached {
                let same_frame = level.session == element.session;
                return Err(Obstacle::Covered(same_frame.then_some(hit)));
            }
        }
        Ok(point)
    }

    pub(crate) fn scroll_to(&mut self, element: &Element) -> Attempt<()> {
        self.call(
            Some(&element.session),
            "DOM.scrollIntoViewIfNeeded",
            json!({"backendNodeId": element.node}),
            LIMIT,
        )
        .map_err(|problem| {
            if problem.to_string().contains("layout") {
                Obstacle::NotVisible
            } else {
                problem.into()
            }
        })?;
        Ok(())
    }

    /// The middle of an element within its own session, or `None` when it has no size.
    fn middle(&mut self, element: &Element) -> Attempt<Option<(f64, f64)>> {
        let quads = self.call(
            Some(&element.session),
            "DOM.getContentQuads",
            json!({"backendNodeId": element.node}),
            LIMIT,
        );
        let quads = match quads {
            Ok(quads) => quads,
            Err(problem) if problem.to_string().contains("compute") => return Ok(None),
            Err(problem) => return Err(problem.into()),
        };
        for quad in quads["quads"].as_array().into_iter().flatten() {
            let side = |index: usize| quad[index].as_f64().unwrap_or_default();
            let xs = [side(0), side(2), side(4), side(6)];
            let ys = [side(1), side(3), side(5), side(7)];
            let size = |all: [f64; 4]| {
                all.iter().copied().fold(f64::MIN, f64::max)
                    - all.iter().copied().fold(f64::MAX, f64::min)
            };
            if size(xs) >= 1.0 && size(ys) >= 1.0 {
                return Ok(Some((
                    xs.iter().sum::<f64>() / 4.0,
                    ys.iter().sum::<f64>() / 4.0,
                )));
            }
        }
        Ok(None)
    }

    /// The middle of an element on the page, and in every frame from another site around it.
    #[allow(clippy::type_complexity)]
    fn place(
        &mut self,
        page: &Page,
        element: &Element,
    ) -> Attempt<((f64, f64), Vec<(Element, (f64, f64))>)> {
        let Some(mut point) = self.middle(element)? else {
            return Err(Obstacle::NotVisible);
        };
        let mut levels = vec![(element.clone(), point)];
        let sessions = self.frame_sessions(&page.session);
        let mut session = element.session.clone();
        while session != page.session {
            let parent = sessions
                .iter()
                .find(|(own, _)| *own == session)
                .and_then(|(_, parent)| parent.clone())
                .ok_or(Obstacle::Replaced)?;
            let (frame, _) = self.main_frame(&session)?;
            let owner = self.call(
                Some(&parent),
                "DOM.getFrameOwner",
                json!({"frameId": frame}),
                LIMIT,
            )?;
            let node = owner["backendNodeId"].as_i64().unwrap_or_default();
            let shape = self.call(
                Some(&parent),
                "DOM.getBoxModel",
                json!({"backendNodeId": node}),
                LIMIT,
            )?;
            let corner = &shape["model"]["content"];
            point.0 += corner[0].as_f64().unwrap_or_default();
            point.1 += corner[1].as_f64().unwrap_or_default();
            let (holder, _) = self.main_frame(&parent)?;
            let owner = Element {
                session: parent.clone(),
                frame: holder,
                node,
            };
            levels.push((owner, point));
            session = parent;
        }
        Ok((point, levels))
    }

    fn mouse(&mut self, page: &Page, kind: &str, at: (f64, f64), more: Value) -> Result<()> {
        let mut event = json!({"type": kind, "x": at.0, "y": at.1});
        for (name, value) in more.as_object().into_iter().flatten() {
            event[name] = value.clone();
        }
        self.call(
            Some(&page.session),
            "Input.dispatchMouseEvent",
            event,
            LIMIT,
        )?;
        Ok(())
    }

    /// Press and release the mouse button.
    pub(crate) fn click_at(&mut self, page: &Page, at: (f64, f64)) -> Result<()> {
        let button = json!({"button": "left", "clickCount": 1});
        self.mouse(page, "mousePressed", at, button.clone())?;
        self.mouse(page, "mouseReleased", at, button)
    }

    /// Turn the mouse wheel by most of a screen.
    pub(crate) fn scroll_page(&mut self, page: &Page, down: bool) -> Result<()> {
        let size = self.call(
            Some(&page.session),
            "Page.getLayoutMetrics",
            json!({}),
            LIMIT,
        )?;
        let view = &size["cssVisualViewport"];
        let width = view["clientWidth"].as_f64().unwrap_or(1280.0);
        let height = view["clientHeight"].as_f64().unwrap_or(800.0);
        let distance = height * if down { 0.9 } else { -0.9 };
        let (frame, _) = self.main_frame(&page.session)?;
        let world = self.world(&page.session, &frame)?;
        self.in_world(page, &world, WATCH_SCROLL)?;
        self.mouse(
            page,
            "mouseWheel",
            (width / 2.0, height / 2.0),
            json!({"deltaX": 0, "deltaY": distance}),
        )?;
        // The page moves a little later. Nothing moves at the end of a page.
        self.in_world(page, &world, SCROLLED)?;
        Ok(())
    }

    pub(crate) fn in_world(&mut self, page: &Page, world: &Value, script: &str) -> Result<Value> {
        let mut answer = self.call(
            Some(&page.session),
            "Runtime.evaluate",
            json!({
                "expression": script,
                "contextId": world,
                "awaitPromise": true,
                "returnByValue": true,
            }),
            LIMIT,
        )?;
        Ok(answer["result"]["value"].take())
    }

    /// Replace the content of a field that already has the focus. Returns false when the page did
    /// not keep the new content.
    pub(crate) fn type_into(
        &mut self,
        page: &Page,
        element: &Element,
        value: &str,
    ) -> Result<bool> {
        let how = self.on_element(element, SELECT_ALL, &[])?;
        match how.as_str() {
            Some("type") if value.is_empty() => self.key(page, "Delete")?,
            Some("type") => {
                // Through the page, which passes it on to the frame that has the focus.
                self.call(
                    Some(&page.session),
                    "Input.insertText",
                    json!({"text": value}),
                    LIMIT,
                )?;
            }
            Some("set") => {
                self.on_element(element, SET_VALUE, &[value.into()])?;
            }
            _ => {
                return Err(Error::browser(
                    "wrong_action",
                    "this item is not a field that text can be typed into",
                ));
            }
        }
        Ok(self.on_element(element, HOLDS, &[value.into()])? == true)
    }

    pub(crate) fn focus(&mut self, element: &Element) -> Attempt<()> {
        self.call(
            Some(&element.session),
            "DOM.focus",
            json!({"backendNodeId": element.node}),
            LIMIT,
        )?;
        Ok(())
    }

    /// Choose an entry of a list.
    pub(crate) fn choose(&mut self, element: &Element, option: &str) -> Result<()> {
        let answer = self.on_element(element, CHOOSE, &[option.into()])?;
        let (code, text) = match answer.as_str() {
            Some("done") => return Ok(()),
            Some("missing") => ("target_not_found", "the list has no such choice"),
            Some("disabled") => ("disabled", "this choice is switched off"),
            _ => (
                "wrong_action",
                "this is not a standard list; click it and then click the choice",
            ),
        };
        Err(Error::browser(code, text))
    }

    /// Press a key, such as `Enter`, `Control+A` or `x`.
    pub(crate) fn key(&mut self, page: &Page, name: &str) -> Result<()> {
        let session = page.session.as_str();
        let key = Key::parse(name)?;
        let mut event = json!({
            "type": if key.text.is_empty() { "rawKeyDown" } else { "keyDown" },
            "key": key.key, "code": key.code, "modifiers": key.modifiers,
            "windowsVirtualKeyCode": key.number, "nativeVirtualKeyCode": key.number,
        });
        if !key.text.is_empty() {
            event["text"] = key.text.into();
        }
        if key.select_all {
            event["commands"] = json!(["selectAll"]);
        }
        self.call(
            Some(session),
            "Input.dispatchKeyEvent",
            event.clone(),
            LIMIT,
        )?;
        event["type"] = "keyUp".into();
        for name in ["text", "commands"] {
            event.as_object_mut().map(|event| event.remove(name));
        }
        self.call(Some(session), "Input.dispatchKeyEvent", event, LIMIT)?;
        Ok(())
    }

    /// What a click on this element, or Enter in it, would submit.
    pub(crate) fn would_submit(&mut self, element: &Element, enter: bool) -> Result<Submit> {
        let answer = self.on_element(element, SUBMIT, &[enter.into()])?;
        let text = |name: &str| answer[name].as_str().unwrap_or_default().to_owned();
        Ok(Submit {
            button: text("button"),
            address: text("address"),
        })
    }

    /// The element that has the keyboard focus, with its session. Looks into frames and shadow DOM.
    pub(crate) fn focused(&mut self, page: &Page) -> Result<Option<(String, i64)>> {
        let mut found = None;
        for (session, _) in self.frame_sessions(&page.session) {
            let (frame, _) = self.main_frame(&session)?;
            let world = self.world(&session, &frame)?;
            let answer = self.call(
                Some(&session),
                "Runtime.evaluate",
                json!({"expression": FOCUSED, "contextId": world}),
                LIMIT,
            )?;
            let Some(object) = answer["result"]["objectId"].as_str() else {
                continue;
            };
            let described = self.call(
                Some(&session),
                "DOM.describeNode",
                json!({"objectId": object}),
                LIMIT,
            )?;
            // The innermost frame comes last and is the one that receives the keys.
            if let Some(node) = described["node"]["backendNodeId"].as_i64() {
                found = Some((session, node));
            }
        }
        Ok(found)
    }

    /// Numbers of an element and everything around it, from the inside out.
    pub(crate) fn with_parents(&mut self, element: &Element) -> Result<Vec<i64>> {
        let mut object = self.object(element, element.node)?;
        let mut numbers = vec![element.node];
        while numbers.len() < 64 {
            let up = self.run_function(element, &object, PARENT, &[], false)?;
            let Some(parent) = up["result"]["objectId"].as_str() else {
                break;
            };
            parent.clone_into(&mut object);
            let described = self.call(
                Some(&element.session),
                "DOM.describeNode",
                json!({"objectId": object}),
                LIMIT,
            )?;
            numbers.extend(described["node"]["backendNodeId"].as_i64());
        }
        Ok(numbers)
    }

    /// The start of the visible text of an element.
    pub(crate) fn text_of(&mut self, element: &Element) -> Result<String> {
        let text = self.on_element(element, TEXT, &[])?;
        Ok(text.as_str().unwrap_or_default().to_owned())
    }

    /// Whether an element still exists in its document.
    pub(crate) fn exists(&mut self, element: &Element) -> Result<bool> {
        match self.on_element(element, "function () { return this.isConnected; }", &[]) {
            Ok(answer) => Ok(answer == true),
            Err(problem) if problem.code() == "browser_refused" => Ok(false),
            Err(problem) => Err(problem),
        }
    }
}

/// A key as the browser wants to hear about it.
#[derive(Debug, PartialEq)]
pub(crate) struct Key {
    key: String,
    code: String,
    text: String,
    number: u32,
    modifiers: u32,
    select_all: bool,
}

impl Key {
    pub(crate) fn parse(name: &str) -> Result<Self> {
        let unknown = || {
            Error::browser(
                "invalid_key",
                "use one character or a name such as Enter, Tab, Escape, ArrowDown or Control+A",
            )
        };
        let mut modifiers = 0;
        let mut rest = name.trim();
        while let Some((modifier, after)) = rest.split_once('+')
            && !after.is_empty()
        {
            modifiers |= match modifier.to_ascii_lowercase().as_str() {
                "alt" => 1,
                "control" | "ctrl" => 2,
                "meta" | "command" => 4,
                "shift" => 8,
                _ => return Err(unknown()),
            };
            rest = after;
        }

        let mut letters = rest.chars();
        let (key, code, text, number) = match (letters.next(), letters.next()) {
            (Some(letter), None) => {
                let upper = letter.to_ascii_uppercase();
                let code = match upper {
                    'A'..='Z' => format!("Key{upper}"),
                    '0'..='9' => format!("Digit{upper}"),
                    _ => String::new(),
                };
                let number = if code.is_empty() { 0 } else { u32::from(upper) };
                (letter.to_string(), code, letter.to_string(), number)
            }
            _ => {
                let (key, number, text) = match rest.to_ascii_lowercase().as_str() {
                    "enter" => ("Enter", 13, "\r"),
                    "tab" => ("Tab", 9, ""),
                    "escape" | "esc" => ("Escape", 27, ""),
                    "backspace" => ("Backspace", 8, ""),
                    "delete" => ("Delete", 46, ""),
                    "home" => ("Home", 36, ""),
                    "end" => ("End", 35, ""),
                    "pageup" => ("PageUp", 33, ""),
                    "pagedown" => ("PageDown", 34, ""),
                    "arrowleft" => ("ArrowLeft", 37, ""),
                    "arrowup" => ("ArrowUp", 38, ""),
                    "arrowright" => ("ArrowRight", 39, ""),
                    "arrowdown" => ("ArrowDown", 40, ""),
                    "space" => (" ", 32, " "),
                    _ => return Err(unknown()),
                };
                let code = if key == " " { "Space" } else { key };
                (key.to_owned(), code.to_owned(), text.to_owned(), number)
            }
        };
        let shortcut = modifiers & (1 | 2 | 4) != 0;
        Ok(Self {
            select_all: modifiers & (2 | 4) != 0 && key.eq_ignore_ascii_case("a"),
            key,
            code,
            text: if shortcut { String::new() } else { text },
            number,
            modifiers,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Key;

    #[test]
    fn keys() {
        let enter = Key::parse("enter").unwrap();
        assert_eq!((enter.key.as_str(), enter.text.as_str()), ("Enter", "\r"));
        let all = Key::parse("Control+a").unwrap();
        assert!(all.select_all && all.text.is_empty() && all.modifiers == 2);
        assert_eq!(Key::parse("+").unwrap().text, "+");
        assert_eq!(Key::parse("ሀ").unwrap().text, "ሀ");
        assert_eq!(Key::parse("Shift+Tab").unwrap().modifiers, 8);
        for bad in ["", "Entre", "Hyper+A"] {
            assert_eq!(Key::parse(bad).unwrap_err().code(), "invalid_key");
        }
    }
}
