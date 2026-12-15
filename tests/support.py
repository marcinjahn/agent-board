"""Shared setup for the session board tests.

Every test runs the real board server on a free port with a fresh state directory, and drives it
over HTTP, as the page and the userscript do, and through the real `session-board` CLI, as the
sessions do. Nothing touches the board of a running installation.

Run the suite from anywhere with:

    python3 -m unittest discover ~/.claude/skills/board/tests
"""

import fcntl
import json
import os
import shutil
import signal
import socket
import subprocess
import tempfile
import time
import unittest
import urllib.error
import urllib.request
from http.client import HTTPException
from pathlib import Path

BIN = Path(__file__).resolve().parent.parent / "bin"
SERVER = BIN / "board-server"
CLI = BIN / "session-board"
DEPLOY_OWNER = "acmegroup"
START_SECONDS = 5
# Far longer than a watcher takes to report: the server answers its held request at once.
REPORT_SECONDS = 6
# Long enough for a watcher to have asked the server, and to have ended if it had a reason to.
IDLE_SECONDS = 2
# What "at once" may take on a busy machine: far less than any wait, pause or poll it is told from.
AT_ONCE_SECONDS = 2
# How long a session that was woken with an input has to confirm it before it is woken again,
# unless a test sets its own: short, so that the tests of repeated reports need not wait long.
REDELIVER_SECONDS = 1
# A time to confirm that no test outlasts.
NEVER_REDELIVER_SECONDS = 3600


def pull_url(repo="acme-garden-search", number=412, owner=DEPLOY_OWNER):
    return f"https://github.com/{owner}/{repo}/pull/{number}"


class Watcher:
    """A `session-board watch` running in the background, as a session runs it."""

    def __init__(self, process):
        self.process = process

    def result(self, timeout=REPORT_SECONDS):
        """(exit status, stdout, stderr) once the watcher ends, or None if it is still watching."""
        try:
            out, err = self.process.communicate(timeout=timeout)
        except subprocess.TimeoutExpired:
            return None
        return self.process.returncode, out, err

    def running(self):
        return self.process.poll() is None

    def stop(self, sig=signal.SIGTERM):
        if self.running():
            self.process.send_signal(sig)
        self.process.communicate(timeout=REPORT_SECONDS)

    def kill(self):
        """Kills the watcher with the request it holds, as the end of its session does."""
        if self.running():
            os.killpg(self.process.pid, signal.SIGKILL)
        self.process.communicate()


class BoardTestCase(unittest.TestCase):
    # Environment of the server and the CLI on top of what every test gets.
    extra_env = {}

    def setUp(self):
        self.state = Path(tempfile.mkdtemp(prefix="session-board-test-"))
        self.addCleanup(shutil.rmtree, self.state, ignore_errors=True)
        self.port = free_port()
        self.env = {
            **os.environ,
            "SESSION_BOARD_STATE": str(self.state),
            "SESSION_BOARD_PORT": str(self.port),
            "SESSION_BOARD_DEPLOY_OWNERS": DEPLOY_OWNER,
            "SESSION_BOARD_REDELIVER_AFTER_SECONDS": str(REDELIVER_SECONDS),
            # The tests may run under a Claude Code, which is not the Claude Code of their sessions.
            "SESSION_BOARD_LIFELINE": "off",
            **self.extra_env,
        }
        self.env.pop("CLAUDE_PID", None)
        self.watchers = []
        self.server_log = self.state / "server.log"
        self.start_server()
        self.addCleanup(self.stop_everything)

    def start_server(self):
        with open(self.server_log, "ab") as log:
            self.server = subprocess.Popen([SERVER], env=self.env, stdout=log, stderr=log)
        deadline = time.monotonic() + START_SECONDS
        while time.monotonic() < deadline:
            try:
                if self.http("GET", "/health")[1] == {"service": "session-board"}:
                    return
            except OSError:
                pass
            time.sleep(0.05)
        self.server.kill()
        self.fail(f"the board server did not start: {self.server_log.read_text()}")

    def stop_everything(self):
        for watcher in self.watchers:
            watcher.kill()
        self.server.terminate()
        try:
            self.server.wait(timeout=START_SECONDS)
        except subprocess.TimeoutExpired:
            self.server.kill()
            self.server.wait()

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
        except (urllib.error.URLError, HTTPException, ConnectionError) as error:
            if isinstance(error, urllib.error.URLError) and isinstance(error.reason, ConnectionRefusedError):
                raise
            return None, None

    def api(self, method, path, body=None):
        status, reply = self.http(method, f"/api/{path}", {} if body is None and method != "GET" else body)
        self.assertEqual(status, 200, reply)
        return reply

    def hand_back(self, sid, item_id, **user_input):
        return self.api("POST", f"sessions/{sid}/items/{item_id}/user", user_input)

    def claim(self, sid, body=None):
        """What a watcher gets when it asks for the user's input once, by default one named w1."""
        return self.api("POST", f"sessions/{sid}/input", body or {"watcher": "w1"})

    def request_deploy(self, url):
        return self.http("POST", "/api/deploy-requests", {"url": url})

    # ---- through the CLI, as the sessions ---------------------------------------------------

    def sb(self, *args, stdin=None):
        return subprocess.run(
            [CLI, *args], env=self.env, input=stdin, capture_output=True, text=True, timeout=30
        )

    def sb_ok(self, *args, stdin=None):
        result = self.sb(*args, stdin=stdin)
        self.assertEqual(result.returncode, 0, result.stderr)
        return result.stdout

    def session(self, sid, **fields):
        self.sb_ok("session", sid, json.dumps(fields or {"title": "test session"}))

    def item(self, sid, item_id, **fields):
        self.sb_ok("item", sid, item_id, json.dumps(fields))

    def show(self, sid):
        return json.loads(self.sb_ok("show", sid))

    def board_item(self, sid, item_id):
        return next(item for item in self.show(sid)["items"] if item["id"] == item_id)

    def page_session(self, sid):
        """The session as the page gets it, which unlike `show` tells the server nothing about
        what the session has read."""
        return next(session for session in self.api("GET", "board")["sessions"] if session["id"] == sid)

    def page_item(self, sid, item_id):
        return next(item for item in self.page_session(sid)["items"] if item["id"] == item_id)

    def start_watcher(self, sid):
        process = subprocess.Popen(
            [CLI, "watch", sid],
            env=self.env,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            start_new_session=True,
        )
        watcher = Watcher(process)
        self.watchers.append(watcher)
        return watcher

    def watch(self, sid, timeout=REPORT_SECONDS):
        """Runs a watcher until it ends; None if it was still watching after `timeout`."""
        watcher = self.start_watcher(sid)
        result = watcher.result(timeout)
        if result is None:
            watcher.stop()
        return result

    def assert_reports(self, sid, *lines):
        result = self.watch(sid)
        self.assertIsNotNone(result, f"the watcher did not report {lines}")
        status, out, err = result
        self.assertEqual(status, 0, err)
        self.assertEqual(sorted(out.splitlines()), sorted(lines))

    def assert_keeps_watching(self, sid):
        self.assertIsNone(self.watch(sid, IDLE_SECONDS), "the watcher ended although there was nothing to report")

    # ---- fixtures -----------------------------------------------------------------------------

    def board_file(self, sid):
        return self.state / "boards" / f"{sid}.json"

    def events(self, name=None):
        log = self.state / "events.jsonl"
        events = [json.loads(line) for line in log.read_text().splitlines()] if log.exists() else []
        return [event for event in events if name is None or event["event"] == name]

    def wait_for_events(self, name, count=1, timeout=REPORT_SECONDS):
        deadline = time.monotonic() + timeout
        while len(self.events(name)) < count and time.monotonic() < deadline:
            time.sleep(0.05)
        return self.events(name)

    def wait_until(self, condition, timeout=REPORT_SECONDS):
        deadline = time.monotonic() + timeout
        while not condition() and time.monotonic() < deadline:
            time.sleep(0.02)
        return condition()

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
        self.sb_ok("ended", stdin=json.dumps({"session_id": sid}))

    def start_listening_watcher(self, sid):
        """A watcher whose request the server holds open."""
        watcher = self.start_watcher(sid)
        self.assertTrue(self.wait_until(lambda: self.page_session(sid)["listening"]), "the watcher did not connect")
        return watcher

    def end_watcher(self, sid, watcher, reason):
        """Tells the server how a watcher that a test plays over HTTP ended, as a real one does."""
        self.api("POST", f"sessions/{sid}/watchers/{watcher}/ended", {"reason": reason})

    def woken_with(self, sid, watcher):
        """What a newly started watcher of that name gets and, by ending with it, wakes its session with."""
        reply = self.claim(sid, {"watcher": watcher, "start": True})
        if reply["handedBack"] or reply["requests"]:
            self.end_watcher(sid, watcher, "handed_back" if reply["handedBack"] else "requested")
        return reply

    def make_hub_session(self, sid="hub"):
        """A deploy hub session whose Claude Code runs, and which has no watcher yet."""
        self.session(sid, title="deploy hub", acceptsDeployRequests=True)
        self.make_live(sid)

    def make_hub(self, sid="hub"):
        """A deploy hub session that listens. Returns its watcher."""
        self.make_hub_session(sid)
        return self.start_listening_watcher(sid)

    def make_hub_between_watchers(self, sid="hub"):
        """A deploy hub session whose watcher has just reported, and which has not started its next."""
        self.make_hub_session(sid)
        self.claim(sid, {"watcher": f"{sid}-reported", "start": True})
        self.end_watcher(sid, f"{sid}-reported", "requested")

    def make_hub_that_was_answered(self, sid="hub"):
        """A deploy hub session whose watcher asked for input just now and was answered at once, so
        that it listens with no request held open."""
        self.make_hub_session(sid)
        self.claim(sid, {"watcher": f"{sid}-answered", "start": True})


def free_port():
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        return probe.getsockname()[1]

