"""Tests with a real browser and a local server."""

import functools
import http.server
import os
import pathlib
import sys
import tempfile
import threading
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))
from saccade_browser import ApprovalNeeded, SaccadeError, Session, StepFailed, look  # noqa: E402

PAGE = """<!DOCTYPE html><meta charset=utf-8><title>T</title><p role=status id=s></p>
<table><tr><th>Item<th>Price</tr><tr><td>ዳቦ<td>10</tr></table>
<label>City <select id=c><option>Adama<option>Hawassa</select></label>
<label>Code <input id=f></label>
<button onclick="s.textContent='Hello '+f.value">Greet</button>
<button onclick="s.textContent='paid'">Pay now</button>"""


class Quiet(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *_):
        pass


class SessionTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.folder = tempfile.TemporaryDirectory()
        pathlib.Path(cls.folder.name, "index.html").write_text(PAGE, "utf-8")
        handler = functools.partial(Quiet, directory=cls.folder.name)
        cls.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler)
        threading.Thread(target=cls.server.serve_forever, daemon=True).start()
        cls.url = f"localhost:{cls.server.server_port}/"

    @classmethod
    def tearDownClass(cls):
        cls.server.shutdown()
        cls.server.server_close()
        cls.folder.cleanup()

    def test_a_complete_task(self):
        with Session() as page:
            self.assertIn('button "Greet"', page.open(self.url))
            self.assertIn("Hawassa", page.select("combobox:City", "Hawassa"))
            page.fill("textbox:Code", "-5 'x'; $(id)")
            changes = page.click("button:Greet", expect={"contains": "Hello -5 'x'; $(id)"})
            self.assertIn("status", changes)
            self.assertEqual(page.table(1), [{"Item": "ዳቦ", "Price": "10"}])
            self.assertEqual(page.receipt()["steps_passed"], 3)
        with self.assertRaises(SaccadeError) as caught:
            page.look()
        self.assertEqual(caught.exception.name, "no_session")

    def test_problems_have_names(self):
        with Session() as page:
            page.open(self.url)
            with self.assertRaises(StepFailed) as caught:
                page.run([{"click": "button:Greet"}, {"click": "button:Gone"}])
            self.assertEqual(caught.exception.name, "target_not_found")
            self.assertEqual(caught.exception.result["steps_passed"], 1)
            with self.assertRaises(SaccadeError) as caught:
                page.run([{"clik": "e1"}])
            self.assertEqual(caught.exception.name, "invalid_steps")

    def test_paying_needs_a_person(self):
        with Session() as page:
            page.open(self.url)
            with self.assertRaises(ApprovalNeeded) as caught:
                page.click("button:Pay now")
            self.assertNotIn("paid", page.look())
            self.assertIn("paid", page.click("button:Pay now", approve=caught.exception.code))

    def test_secrets_are_hidden(self):
        with Session() as page:
            page.open(self.url)
            page.fill("textbox:Code", "secret-4711", secret=True)
            page.click("button:Greet")
            view = page.look(full=True)
            self.assertIn("Hello [redacted]", view)
            self.assertNotIn("4711", view)
        self.assertNotIn("SACCADE_PY_SECRET", os.environ)

    def test_read_once(self):
        self.assertIn('button "Greet"', look(self.url, max_tokens=300))
        with self.assertRaises(SaccadeError) as caught:
            look("--help")
        self.assertEqual(caught.exception.name, "navigation_failed")
        with self.assertRaises(SaccadeError) as caught:
            look(self.url, program="no-such-saccade")
        self.assertEqual(caught.exception.name, "program_not_found")


if __name__ == "__main__":
    unittest.main()
