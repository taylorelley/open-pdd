"""End-to-end check of the OpenCode adapter against a real OpenCode binary.

Skipped unless OPENCODE_BIN names an OpenCode executable (V1 1.x or V2 2.x).
No model is needed: OpenCode talks to a small local server that speaks the
OpenAI chat API and answers the first turn with one scripted tool call. The
test then checks what happened to the file and what OpenCode sent back as the
tool's result, so a refusal is known to come from the open-pdd guard.

  OPENCODE_BIN=/path/to/opencode python3 -m unittest agents/tests/test_opencode_e2e.py -v

Everything runs in a temporary HOME, so the user's own OpenCode config,
sessions and plugins are neither read nor changed. All data is synthetic.
"""

import http.server
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import threading
import unittest

REPO = pathlib.Path(__file__).resolve().parents[2]
OPENCODE = os.environ.get("OPENCODE_BIN")


class MockModel:
    """OpenAI-compatible chat endpoint: one tool call, then "done"."""

    def __init__(self):
        self.call = None
        self.results: list[str] = []
        mock = self

        class Handler(http.server.BaseHTTPRequestHandler):
            def log_message(self, *a):
                pass

            def do_GET(self):  # model list
                self._json({"data": [{"id": "m", "object": "model"}]})

            def do_POST(self):
                body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
                msgs = body.get("messages", [])
                for m in msgs:
                    if m.get("role") == "tool":
                        content = m.get("content")
                        mock.results.append(content if isinstance(content, str) else json.dumps(content))
                answered = any(m.get("role") == "tool" for m in msgs)
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream")
                self.end_headers()
                base = {"id": "c1", "object": "chat.completion.chunk", "created": 0, "model": "m"}
                if answered or not body.get("tools") or mock.call is None:
                    delta, finish = {"role": "assistant", "content": "done"}, "stop"
                else:
                    name, args = mock.call
                    delta = {"role": "assistant", "tool_calls": [{"index": 0, "id": "call_1", "type": "function",
                             "function": {"name": name, "arguments": json.dumps(args)}}]}
                    finish = "tool_calls"
                for chunk in ({"index": 0, "delta": delta, "finish_reason": None},
                              {"index": 0, "delta": {}, "finish_reason": finish}):
                    self.wfile.write(b"data: " + json.dumps({**base, "choices": [chunk]}).encode() + b"\n\n")
                self.wfile.write(b"data: [DONE]\n\n")

            def _json(self, data):
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.end_headers()
                self.wfile.write(json.dumps(data).encode())

        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        self.port = self.server.server_address[1]
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    def close(self):
        self.server.shutdown()


@unittest.skipUnless(OPENCODE, "set OPENCODE_BIN to an OpenCode executable to run this test")
class OpenCodeEndToEnd(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        out = subprocess.run([OPENCODE, "--version"], capture_output=True, text=True, timeout=60)
        version = re.search(r"(\d+)\.\d+\.\d+", out.stdout + out.stderr)
        assert version, f"cannot read the OpenCode version from: {out.stdout!r}"
        cls.v2 = version.group(1) == "2"
        # A private server per run where the release offers one (V2 from about 2.1).
        run_help = subprocess.run([OPENCODE, "run", "--help"], capture_output=True, text=True, timeout=60)
        cls.standalone = ["--standalone"] if "--standalone" in run_help.stdout + run_help.stderr else []
        cls.model = MockModel()

    @classmethod
    def tearDownClass(cls):
        cls.model.close()

    def setUp(self):
        self.tmp = pathlib.Path(tempfile.mkdtemp(prefix="pdd-oc-"))
        self.home = self.tmp / "home"
        self.config = self.home / ".config" / "opencode"
        self.config.mkdir(parents=True)
        (self.config / "opencode.json").write_text(json.dumps({
            "$schema": "https://opencode.ai/config.json",
            "provider": {"mock": {"npm": "@ai-sdk/openai-compatible", "name": "Mock",
                                  "options": {"baseURL": f"http://127.0.0.1:{self.model.port}/v1", "apiKey": "x"},
                                  "models": {"m": {"name": "m", "tool_call": True}}}},
        }))
        self.model.results.clear()

    def tearDown(self):
        shutil.rmtree(self.tmp, ignore_errors=True)

    def project(self, name: str, install: bool = True, opt_in: bool = False) -> pathlib.Path:
        proj = self.tmp / name
        proj.mkdir()
        subprocess.run(["git", "init", "-q"], cwd=proj, check=True)
        if install:
            subprocess.run([sys.executable, str(REPO / "scripts" / "pdd_agents.py"), "install", str(proj)],
                           check=True, capture_output=True)
        else:
            (proj / "AGENTS.md").write_text("# Rules\n")
            if opt_in:
                shutil.copy(REPO / "agents" / "adapters" / "pdd-agent.default.json", proj / "pdd-agent.json")
        return proj

    def run_tool(self, proj: pathlib.Path, tool: str, args: dict) -> str:
        """Have OpenCode run one tool call in proj; return the tool result OpenCode reported."""
        if not self.v2:  # V1 tool ids and argument names
            tool = {"shell": "bash"}.get(tool, tool)
            args = {{"path": "filePath", "id": "name"}.get(k, k): v for k, v in args.items()}
        self.model.call = (tool, args)
        # PWD too: some 2.0.x releases take the project directory from $PWD, not the real cwd.
        env = {**os.environ, "PWD": str(proj), "HOME": str(self.home), "XDG_CONFIG_HOME": str(self.home / ".config"),
               "XDG_DATA_HOME": str(self.home / ".local/share"), "XDG_STATE_HOME": str(self.home / ".local/state"),
               "XDG_CACHE_HOME": str(self.home / ".cache"), "OPENCODE_DISABLE_MODELS_FETCH": "1"}
        env.pop("CLAUDE_PROJECT_DIR", None)  # it would point the guard at another root
        cmd = [OPENCODE, "run"] + self.standalone + ["-m", "mock/m", "go"]
        self.model.results.clear()  # each call must produce its own result
        proc = subprocess.run(cmd, cwd=proj, env=env, capture_output=True, text=True, timeout=300)
        self.assertEqual(proc.returncode, 0, f"opencode run failed:\n{proc.stdout}\n{proc.stderr}")
        self.assertTrue(self.model.results, f"OpenCode reported no tool result:\n{proc.stdout}\n{proc.stderr}")
        if os.environ.get("PDD_E2E_DEBUG"):
            print(f"\n--- {tool} {args}\n{proc.stdout[-1500:]}\n{proc.stderr[-1500:]}\nresult: {self.model.results[-1]}")
        return self.model.results[-1]

    def assert_refused(self, proj, rel, tool, args):
        before = (proj / rel).read_text()
        result = self.run_tool(proj, tool, args)
        self.assertIn("open-pdd guard", result)
        self.assertEqual((proj / rel).read_text(), before)

    def test_project_install_guards_write_edit_and_shell(self):
        proj = self.project("proj")
        self.assert_refused(proj, "AGENTS.md", "write", {"path": "AGENTS.md", "content": "gone\n"})
        first = (proj / "AGENTS.md").read_text().splitlines()[0]
        self.assert_refused(proj, "AGENTS.md", "edit", {"path": "AGENTS.md", "oldString": first,
                                                       "newString": "changed"})
        self.assert_refused(proj, "AGENTS.md", "shell", {"command": "echo gone > AGENTS.md", "description": "x"})

    def test_model_cannot_load_the_human_only_approve_command(self):
        proj = self.project("proj")
        result = self.run_tool(proj, "skill", {"id": "pdd-approve"})
        self.assertIn("open-pdd guard", result)
        self.assertIn("for people only", result)

    def test_project_install_allows_ordinary_writes(self):
        proj = self.project("proj")
        result = self.run_tool(proj, "write", {"path": "notes.txt", "content": "hello\n"})
        self.assertNotIn("open-pdd guard", result)
        self.assertEqual((proj / "notes.txt").read_text(), "hello\n")

    def test_global_install_guards_only_projects_that_opt_in(self):
        subprocess.run([sys.executable, str(REPO / "scripts" / "pdd_agents.py"), "install", "--global",
                        str(self.config)], check=True, capture_output=True)
        other = self.project("other", install=False)
        result = self.run_tool(other, "write", {"path": "AGENTS.md", "content": "free\n"})
        self.assertNotIn("open-pdd guard", result)
        self.assertEqual((other / "AGENTS.md").read_text(), "free\n")
        opted = self.project("opted", install=False, opt_in=True)
        self.assert_refused(opted, "AGENTS.md", "write", {"path": "AGENTS.md", "content": "gone\n"})
        # A git repository nested in the opted-in project has not opted in itself.
        nested = opted / "vendor" / "lib"
        nested.mkdir(parents=True)
        subprocess.run(["git", "init", "-q"], cwd=nested, check=True)
        (nested / "AGENTS.md").write_text("# Rules\n")
        result = self.run_tool(nested, "write", {"path": "AGENTS.md", "content": "free\n"})
        self.assertNotIn("open-pdd guard", result)
        self.assertEqual((nested / "AGENTS.md").read_text(), "free\n")


if __name__ == "__main__":
    unittest.main()
