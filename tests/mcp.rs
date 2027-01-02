//! The MCP server, used the way an agent's program uses it.

mod common;

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{Value, json};
use tempfile::TempDir;

use common::{assert_clean, no_browser, private_folder, serve, serve_pages, temp_for};

struct Client {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    temp: TempDir,
    _run: TempDir,
    /// What the person answers, or `None` when the program cannot ask.
    person: Option<bool>,
    questions: Vec<String>,
    id: u64,
}

impl Client {
    fn start(person: Option<bool>) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let run = private_folder();
        let mut command = Command::new(env!("CARGO_BIN_EXE_saccade"));
        let mut child = temp_for(&mut command, temp.path())
            .args(["mcp", "--secret", "PIN"])
            .env("PIN", "secret-9876")
            .env("OTHER_KEY", "never-tell-5555")
            .env("SACCADE_RUNTIME_DIR", run.path())
            .current_dir(run.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut client = Self {
            input: child.stdin.take().unwrap(),
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
            temp,
            _run: run,
            person,
            questions: Vec::new(),
            id: 0,
        };
        let abilities = if person.is_some() {
            json!({"elicitation": {}})
        } else {
            json!({})
        };
        let hello = client.ask(
            "initialize",
            &json!({"protocolVersion": "2025-06-18", "capabilities": abilities,
                    "clientInfo": {"name": "test", "version": "1"}}),
        );
        assert_eq!(hello["result"]["protocolVersion"], "2025-06-18");
        client.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        client
    }

    fn send(&mut self, message: &Value) {
        writeln!(self.input, "{message}").unwrap();
    }

    fn receive(&mut self) -> Value {
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }

    fn ask(&mut self, method: &str, params: &Value) -> Value {
        self.id += 1;
        let id = self.id;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let message = self.receive();
            if message["method"] == "elicitation/create" {
                let question = message["params"]["message"].as_str().unwrap();
                self.questions.push(question.to_owned());
                let answer = json!({"action": "accept", "content": {"allow": self.person}});
                self.send(&json!({"jsonrpc": "2.0", "id": message["id"], "result": answer}));
                continue;
            }
            assert_eq!(message["id"], id);
            return message;
        }
    }

    /// Call a tool. Returns whether it worked, and its text.
    fn tool(&mut self, name: &str, arguments: Value) -> (bool, String) {
        let answer = self.ask("tools/call", &json!({"name": name, "arguments": arguments}));
        let result = &answer["result"];
        let text = result["content"][0]["text"].as_str().unwrap().to_owned();
        (result["isError"] == false, text)
    }

    fn end(mut self) {
        drop(self.input);
        assert!(self.child.wait().unwrap().success());
        assert_clean(self.temp.path());
    }
}

#[test]
fn an_agent_can_finish_the_shop_task() {
    if no_browser() {
        return;
    }
    let mut client = Client::start(None);
    let tools = client.ask("tools/list", &json!({}));
    assert_eq!(tools["result"]["tools"].as_array().unwrap().len(), 4);

    let (ok, text) = client.tool("look", json!({}));
    assert!(!ok && text.contains("no_session"), "{text}");
    let address = format!("localhost:{}/shop-en.html", serve());
    let (ok, text) = client.tool("open", json!({"url": address, "goal": "Notebook"}));
    assert!(
        ok && text.contains("button \"Add\" in \"Notebook 1 50 birr\""),
        "{text}"
    );
    // The hint for the next part must fit the arguments of this tool.
    let cursor = text
        .lines()
        .find_map(|line| line.strip_prefix("next part: cursor "));
    let (ok, text) = client.tool(
        "look",
        json!({"cursor": cursor.unwrap(), "goal": "Notebook"}),
    );
    assert!(ok && text.contains("button \"Checkout\""), "{text}");
    let (ok, text) = client.tool(
        "run",
        json!({"steps": [
            {"click": "button:Add", "in": "Notebook 1", "expect": {"contains": "Notebook 1 was added"}},
            {"click": "button:Checkout", "expect": {"role": "dialog"}},
            {"click": "button:Confirm order", "expect": {"name": "Order placed"}}
        ]}),
    );
    assert!(ok && text.contains("passed 3 of 3"), "{text}");
    let (ok, text) = client.tool("session", json!({"action": "receipt"}));
    assert!(ok && text.contains("tool descriptions"), "{text}");
    client.end();
}

#[test]
fn mistakes_get_an_answer() {
    if no_browser() {
        return;
    }
    let mut client = Client::start(None);
    writeln!(client.input, "not json").unwrap();
    assert_eq!(client.receive()["error"]["code"], -32700);
    assert_eq!(
        client.ask("resources/list", &json!({}))["error"]["code"],
        -32601
    );
    let unknown = client.ask("tools/call", &json!({"name": "shell", "arguments": {}}));
    assert_eq!(unknown["error"]["code"], -32602);
    let (ok, text) = client.tool("open", json!({"address": "x"}));
    assert!(!ok && text.contains("invalid_arguments"), "{text}");
    let (ok, text) = client.tool("open", json!({"url": "localhost:1"}));
    assert!(!ok && text.contains("navigation_failed"), "{text}");
    let (ok, text) = client.tool("run", json!({"steps": [{"clck": "e1"}]}));
    assert!(
        !ok && text.contains("step 1: unknown field `clck`"),
        "{text}"
    );
    client.end();
}

#[test]
fn only_the_person_can_approve_and_only_named_secrets_are_used() {
    if no_browser() {
        return;
    }
    let (port, _) = serve_pages(json!({
        "": "<p role=status id=s></p><label>Note <input oninput='t.textContent=this.value'></label>\
             <p id=t></p><button onclick=\"s.textContent='paid'\">Pay now</button>"
    }));
    let pay = json!({"steps": [
        {"fill": "textbox:Note", "value": "x"},
        {"click": "button:Pay now", "expect": {"role": "status", "name": "paid"}}
    ]});
    for (person, paid) in [(None, false), (Some(false), false), (Some(true), true)] {
        let mut client = Client::start(person);
        client.tool("open", json!({"url": format!("localhost:{port}")}));
        let (ok, text) = client.tool("run", pay.clone());
        assert_eq!(ok, paid, "{text}");
        assert!(
            !text.contains("--approve"),
            "the agent can see the code: {text}"
        );
        assert_eq!(client.questions.len(), usize::from(person.is_some()));
        assert!(
            client
                .questions
                .iter()
                .all(|asked| asked.contains("Pay now"))
        );
        let (_, text) = client.tool("look", json!({}));
        assert_eq!(text.contains("status \"paid\""), paid, "{text}");

        let steps = json!({"steps": [{"fill": "textbox:Note", "value_env": "OTHER_KEY"}]});
        let (ok, text) = client.tool("run", steps);
        assert!(!ok && text.contains("secret_missing"), "{text}");
        let steps = json!({"steps": [{"fill": "textbox:Note", "value_env": "PIN"}]});
        let (ok, text) = client.tool("run", steps);
        assert!(
            ok && text.contains("[redacted]") && !text.contains("9876"),
            "{text}"
        );
        client.end();
    }
}
