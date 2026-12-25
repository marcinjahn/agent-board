"""The Python fixture for outside consumers of agent-board, such as the tests of `deploy-watch`.

Every test runs the real board on a free port with a fresh state directory, started with
`bin/agent-board serve`, and drives it over HTTP, as the page and the userscript do, and through
the real `agent-board` CLI, as the sessions do. What no command writes, the fixture writes into
the board files itself. Nothing touches the board of a running installation.

Load it by file path, as `deploy-watch` does:

    spec = importlib.util.spec_from_file_location("board_test_support", ".../board/tests/support.py")
"""

import fcntl
import http.client
import json
import os
import pathlib
import re
import shutil
import socket
import subprocess
import tempfile
import time
import unittest
import urllib.error
import urllib.request

BIN = pathlib.Path(__file__).resolve().parent.parent / "bin"
CLI = BIN / "agent-board"
DEPLOY_OWNER = "acmegroup"
START_SECONDS = 5
BOARD_VERSION = 1
# The states of a deployment row that `agent-board deployment state` sets.
ROW_STATES = ("queued", "merging", "deploying", "needs_you", "succeeded", "failed", "cancelled")


def pull_url(repo="acme-garden-search", number=412, owner=DEPLOY_OWNER):
    return f"https://github.com/{owner}/{repo}/pull/{number}"


def _row_id(url):
    """The id `agent-board deployment add` gives the row of `url`, or None if it takes no such address."""
    address = re.fullmatch(r"https://github\.com/[^/]+/([^/]+)/(pull|actions/runs)/(\d+)", url or "")
    if address is None:
        return None
    repository, kind, number = address.groups()
    return f"deploy-{repository}-{number}" if kind == "pull" else f"deploy-{repository}-run-{number}"


def _now():
    return time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())


class BoardTestCase(unittest.TestCase):
    # Environment of the server and the CLI on top of what every test gets.
    extra_env = {}

    def setUp(self):
        self.state = pathlib.Path(tempfile.mkdtemp(prefix="agent-board-test-"))
        self.addCleanup(shutil.rmtree, self.state, ignore_errors=True)
        self.port = free_port()
        self.programs = pathlib.Path(tempfile.mkdtemp(prefix="agent-board-test-programs-"))
        self.addCleanup(shutil.rmtree, self.programs, ignore_errors=True)
        self._write_failing_gh()
        self.env = {
            "PATH": os.pathsep.join([str(self.programs), os.environ.get("PATH", os.defpath)]),
            "HOME": str(self.state / "home"),
            "AGENT_BOARD_STATE": str(self.state),
            "AGENT_BOARD_PORT": str(self.port),
            "AGENT_BOARD_RUNTIME_DIR": str(self.state / "run"),
            "AGENT_BOARD_PROJECTS_DIR": str(self.state / "home" / ".claude" / "projects"),
            "AGENT_BOARD_DEPLOY_OWNERS": DEPLOY_OWNER,
            **self.extra_env,
        }
        # The tests may run under a Claude Code, which is not the Claude Code of their sessions.
        self.env.pop("CLAUDE_PID", None)
        self.server_log = self.state / "server.log"
        self.start_server()
        self.addCleanup(self._stop_server)

    def _write_failing_gh(self):
        """No test's server reads pull requests from GitHub."""
        program = self.programs / "gh"
        program.write_text("#!/bin/sh\nprintf 'this test has no GitHub\\n' >&2\nexit 1\n")
        program.chmod(0o755)

    def start_server(self):
        with open(self.server_log, "ab") as log:
            self._server = subprocess.Popen([CLI, "serve"], env=self.env, stdout=log, stderr=log)
        deadline = time.monotonic() + START_SECONDS
        while time.monotonic() < deadline:
            try:
                # The health answer keeps the name from before the board was renamed, so that old and
                # new binaries recognise each other's server.
                if self.http("GET", "/health")[1] == {"service": "session-board"}:
                    return
            except OSError:
                pass
            time.sleep(0.05)
        self._server.kill()
        self.fail(f"the board server did not start: {self.server_log.read_text()}")

    def _stop_server(self):
        self._server.terminate()
        try:
            self._server.wait(timeout=START_SECONDS)
        except subprocess.TimeoutExpired:
            self._server.kill()
            self._server.wait()

    # ---- over HTTP, as the page and the userscript ----------------------------------------

    def http(self, method, path, body=None, headers=None):
        """(status, decoded JSON body) of a request, or (None, None) if the server dropped it."""
        data = None if body is None else json.dumps(body).encode()
        request = urllib.request.Request(
            f"http://127.0.0.1:{self.port}{path}",
            data=data,
            method=method,
            headers={"Content-Type": "application/json", **(headers or {})},
        )
        try:
            with urllib.request.urlopen(request, timeout=10) as response:
                return response.status, json.loads(response.read() or b"null")
        except urllib.error.HTTPError as error:
            with error:
                return error.code, json.loads(error.read() or b"null")
        except (urllib.error.URLError, http.client.HTTPException, ConnectionError) as error:
            if isinstance(error, urllib.error.URLError) and isinstance(error.reason, ConnectionRefusedError):
                raise
            return None, None

    def api(self, method, path, body=None):
        status, reply = self.http(method, f"/api/{path}", {} if body is None and method != "GET" else body)
        self.assertEqual(status, 200, reply)
        return reply

    def request_deploy(self, url):
        return self.http("POST", "/api/deploy-requests", {"url": url})

    # ---- what the sessions write ------------------------------------------------------------

    def sb(self, *args, stdin=None):
        return subprocess.run(
            [CLI, *args], env=self.env, input=stdin, capture_output=True, text=True, timeout=30
        )

    def sb_ok(self, *args, stdin=None):
        result = self.sb(*args, stdin=stdin)
        self.assertEqual(result.returncode, 0, result.stderr)
        return result.stdout

    def session(self, sid, **fields):
        """Sets fields on the session's board, which is created if there is none."""
        board = self._read_board(sid) or {
            "version": BOARD_VERSION,
            "session": {"archived": False},
            "items": {},
            "deliveries": {},
        }
        board["session"].update(fields or {"title": "test session"}, updatedAt=_now())
        self._write_board(sid, board)

    def item(self, sid, item_id, **fields):
        """Writes an item of the session's board, a `deploy` item as the row of a deploy hub."""
        if fields.get("kind") == "deploy":
            self._deployment_row(sid, item_id, fields)
        else:
            self.sb_ok("item", "--session", sid, item_id, json.dumps(fields))

    def _deployment_row(self, sid, item_id, fields):
        """Writes what the `deployment` verbs can through them, and the rest into the board file."""
        rest = {key: value for key, value in fields.items() if key != "kind"}
        if _row_id(rest.get("url")) == item_id:
            title = ("--title", rest["title"]) if "title" in rest else ()
            self.sb_ok("deployment", "add", "--session", sid, rest.pop("url"), *title)
        board = self._read_board(sid)
        self.assertIsNotNone(board, f"session {sid} has no board")
        if item_id in board["items"]:
            row = ("--session", sid, item_id)
            if rest.get("deployState") in ROW_STATES:
                note = ("--note", rest.pop("note")) if "note" in rest else ()
                self.sb_ok("deployment", "state", *row, rest.pop("deployState"), *note)
            elif "note" in rest:
                self.sb_ok("deployment", "note", *row, rest.pop("note"))
            board = self._read_board(sid)
        written = board["items"].get(item_id, {})
        rest = {key: value for key, value in rest.items() if written.get(key) != value}
        if rest or item_id not in board["items"]:
            item = board["items"].setdefault(item_id, {"kind": "deploy", "status": "open"})
            item.update(rest, updatedAt=_now())
            self._write_board(sid, board)

    def show(self, sid):
        return json.loads(self.sb_ok("show", "--session", sid))

    # ---- fixtures -----------------------------------------------------------------------------

    def board_file(self, sid):
        return self.state / "boards" / f"{sid}.json"

    def _read_board(self, sid):
        file = self.board_file(sid)
        return json.loads(file.read_text()) if file.exists() else None

    def _write_board(self, sid, board):
        """Replaces the session's board file.

        The running server reads it again at every request, but does not wait for this write: call
        this only while no request that writes the board is under way. A board or item made here
        has no sequence number, which only the server gives out.
        """
        file = self.board_file(sid)
        file.parent.mkdir(parents=True, exist_ok=True)
        partial = file.with_suffix(".partial")
        partial.write_text(json.dumps(board))
        partial.replace(file)

    def events(self, name=None):
        log = self.state / "events.jsonl"
        events = [json.loads(line) for line in log.read_text().splitlines()] if log.exists() else []
        return [event for event in events if name is None or event["event"] == name]

    def make_live(self, sid):
        """Marks the session's Claude Code as running for the rest of the test, as its lifeline does."""
        lifelines = self.state / "lifelines"
        lifelines.mkdir(exist_ok=True)
        # A test may mark a session as running more than once; a new file takes the place of
        # the one it holds already.
        (lifelines / sid).unlink(missing_ok=True)
        lifeline = open(lifelines / sid, "a")
        self.addCleanup(lifeline.close)
        fcntl.flock(lifeline, fcntl.LOCK_EX)

    def make_ended(self, sid):
        """Marks the session's Claude Code as ended, as the SessionEnd hook does."""
        (self.state / "lifelines" / sid).unlink(missing_ok=True)


def free_port():
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        return probe.getsockname()[1]
