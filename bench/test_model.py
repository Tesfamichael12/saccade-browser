"""Tests model.py without a model: a server on this computer answers in the place of the API.

Needs 'pip install anthropic' and Chrome, but no key and no money:  python3 bench/test_model.py
"""
import http.server
import json
import os
import pathlib
import subprocess
import sys
import tempfile
import threading
import unittest

BENCH = pathlib.Path(__file__).resolve().parent
ORDER = [{"click": {"role": "button", "name": "Add", "in": "Notebook 1"}}, {"click": {"role": "button", "name": "Add", "in": "Pen 2"}},
         {"click": "button:Checkout"}, {"click": "button:Confirm order"}]


class Api:
    """Plays the model. Each script is a list of tool calls, and then a text."""

    def __init__(self, script):
        self.asked, api = [], self

        class Handler(http.server.BaseHTTPRequestHandler):
            def log_message(self, *_):
                pass

            def do_POST(self):
                body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                api.asked.append(body)
                turn = script[sum(message["role"] == "assistant" for message in body["messages"])]
                if isinstance(turn, str):
                    content, stop = [{"type": "text", "text": turn}], "end_turn"
                else:
                    name, given = turn
                    url = body["messages"][0]["content"].split()[1]
                    given = json.loads(json.dumps(given).replace("{url}", url))
                    content, stop = [{"type": "tool_use", "id": f"toolu_{len(api.asked)}", "name": name, "input": given}], "tool_use"
                usage = {"input_tokens": 10, "cache_creation_input_tokens": 1000, "cache_read_input_tokens": 2000, "output_tokens": 100}
                data = json.dumps({"id": "msg_1", "type": "message", "role": "assistant", "model": body["model"], "content": content,
                                   "stop_reason": stop, "stop_sequence": None, "usage": usage}).encode()
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)

        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.address = f"http://127.0.0.1:{self.server.server_port}"


def run(script, limit="5"):
    api = Api(script)
    with tempfile.TemporaryDirectory() as folder:
        output = pathlib.Path(folder, "model.json")
        done = subprocess.run([sys.executable, BENCH / "model.py", "--run", "--limit", limit, "--tools", "saccade", "--tasks", "shop-en", "--repeat", "1", "--output", output],
                              env={**os.environ, "ANTHROPIC_BASE_URL": api.address, "ANTHROPIC_API_KEY": "not-a-key"}, capture_output=True, text=True, timeout=120)
        api.server.shutdown()
        return json.loads(output.read_text()), api.asked, done


class ModelTest(unittest.TestCase):
    def test_a_finished_order_is_a_success(self):
        result, asked, done = run([["open", {"url": "{url}"}], ["run", {"steps": ORDER}], "DONE, both were ordered."])
        self.assertEqual(done.returncode, 0, done.stderr)
        [one] = result["runs"]
        self.assertTrue(one["success"], one)
        self.assertEqual((one["requests"], one["calls"], one["false_success"]), (3, 2, False))
        self.assertAlmostEqual(one["cost"], 3 * (10 * 4 + 1000 * 5 + 2000 * 0.2 + 100 * 20) / 1e6, places=5)
        self.assertEqual({tool["name"] for tool in asked[0]["tools"]}, {"open", "look", "run", "session"})
        self.assertIn("Order placed", json.dumps(asked[2]["messages"][-1]))

    def test_an_empty_claim_is_not_a_success(self):
        result, _, _ = run([["open", {"url": "{url}"}], "DONE, I ordered everything."])
        [one] = result["runs"]
        self.assertEqual((one["success"], one["false_success"]), (False, True))

    def test_a_wrong_call_goes_back_to_the_model(self):
        result, asked, _ = run([["fly", {"tool": "x"}], "FAILED"])
        self.assertIsNone(result["runs"][0]["error"])
        self.assertTrue(asked[1]["messages"][-1]["content"][0]["is_error"])

    def test_the_limit_is_never_passed(self):
        result, asked, done = run(["DONE"], limit="0.1")
        self.assertEqual((len(asked), result["about"]["spent"], result["about"]["complete"]), (0, 0, False))
        self.assertEqual(done.returncode, 1)


if __name__ == "__main__":
    unittest.main()
