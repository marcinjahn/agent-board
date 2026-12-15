"""How sessions, the page and the deploy userscript work together through the board server."""

import json
import subprocess
import threading
import time
import unittest
from datetime import datetime
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from support import AT_ONCE_SECONDS, CLI, IDLE_SECONDS, BoardTestCase, pull_url


class BoardWrites(BoardTestCase):
    def test_session_and_item_fields_are_stored_and_read_back(self):
        self.session("s1", title="updating icons", goal="new icon set", state="working", now="drawing")
        self.item("s1", "merge-pr-1", kind="action", title="Merge #1", order=1)

        board = self.show("s1")

        self.assertEqual(
            {key: board[key] for key in ("id", "title", "goal", "state", "now")},
            {"id": "s1", "title": "updating icons", "goal": "new icon set", "state": "working", "now": "drawing"},
        )
        self.assertEqual(
            [(item["id"], item["kind"], item["title"], item["status"]) for item in board["items"]],
            [("merge-pr-1", "action", "Merge #1", "open")],
        )

    def test_a_write_changes_only_the_fields_it_holds(self):
        self.session("s1", title="first", goal="the goal")
        self.item("s1", "a", kind="action", title="Do it", why="because")

        self.session("s1", title="second")
        self.item("s1", "a", why="changed")

        board = self.show("s1")
        self.assertEqual((board["title"], board["goal"]), ("second", "the goal"))
        self.assertEqual((board["items"][0]["title"], board["items"][0]["why"]), ("Do it", "changed"))

    def test_fields_the_server_derives_cannot_be_written_by_a_session(self):
        self.session(
            "s1", title="t", id="other", items=[], needsYou=7, live="yes", listening="yes", unconfirmed=7,
            unwatched="yes", unreadable="yes", updatedAt="2000-01-01T00:00:00Z",
        )
        self.item(
            "s1", "a", kind="action", title="Do it", id="b", user={"done": True}, pending=True, unconfirmed=True,
            updatedAt="2000-01-01T00:00:00Z",
        )

        board = self.show("s1")

        self.assertEqual((board["id"], board["needsYou"], board["unconfirmed"]), ("s1", 1, 0))
        self.assertIsInstance(board["live"], bool)
        self.assertIs(board["listening"], False)
        self.assertIs(board["unwatched"], False)
        self.assertNotIn("unreadable", board)
        self.assertNotIn("pending", board["items"][0])
        self.assertNotIn("unconfirmed", board["items"][0])
        self.assertNotEqual(board["updatedAt"], "2000-01-01T00:00:00Z")
        item = board["items"][0]
        self.assertEqual(item["id"], "a")
        self.assertNotIn("user", item)
        self.assertNotEqual(item["updatedAt"], "2000-01-01T00:00:00Z")

    def test_needs_you_counts_open_actions_and_decisions_not_yet_handed_back(self):
        self.session("s1")
        self.item("s1", "act", kind="action", title="a")
        self.item("s1", "pick", kind="decision", title="b")
        self.item("s1", "handled", kind="action", title="c")
        self.item("s1", "closed", kind="action", title="d", status="done")
        self.item("s1", "pr", kind="pr", title="e")
        self.hand_back("s1", "handled", done=True)

        self.assertEqual(self.show("s1")["needsYou"], 2)

    def test_resolved_at_is_set_when_an_item_leaves_open_and_cleared_when_it_reopens(self):
        self.session("s1")
        self.item("s1", "a", kind="action", title="a")

        self.item("s1", "a", status="dropped")
        self.assertIn("resolvedAt", self.board_item("s1", "a"))

        self.item("s1", "a", status="open")
        self.assertNotIn("resolvedAt", self.board_item("s1", "a"))

    def test_options_the_page_cannot_draw_are_refused_and_leave_the_item_as_it_was(self):
        self.session("s1")
        self.item("s1", "pick", kind="decision", title="Pick", options=[{"label": "A", "detail": "first"}, {"label": "B"}])

        for options in (["A", "B"], [{"detail": "no label"}], [{"label": " "}], [{"label": "A", "detail": 1}], "A"):
            with self.subTest(options=options):
                result = self.sb("item", "s1", "pick", json.dumps({"title": "Changed", "options": options}))

                self.assertNotEqual(result.returncode, 0)
                self.assertIn('options must be a list of {"label": "...", "detail": "..."} objects', result.stderr)

        item = self.board_item("s1", "pick")
        self.assertEqual((item["title"], item["options"]), ("Pick", [{"label": "A", "detail": "first"}, {"label": "B"}]))

    def test_a_link_that_is_not_named_is_refused_unless_it_is_of_a_pull_request_item(self):
        self.session("s1")

        result = self.sb("item", "s1", "edit", json.dumps({"kind": "action", "title": "Edit it", "url": "https://example.com/d/1"}))
        self.item("s1", "pr-412", kind="pr", title="Fix", url=pull_url())

        self.assertNotEqual(result.returncode, 0)
        self.assertIn("say in linkLabel what the url leads to", result.stderr)
        self.assertEqual([item["id"] for item in self.show("s1")["items"]], ["pr-412"])

    def test_a_named_link_is_stored_and_its_item_can_be_written_to_without_naming_it_again(self):
        self.session("s1")
        self.item("s1", "edit", kind="action", title="Edit it", url="https://example.com/d/1", linkLabel="Dashboard")

        self.item("s1", "edit", url="https://example.com/d/2")

        self.assertEqual(self.board_item("s1", "edit")["url"], "https://example.com/d/2")

    def test_an_item_needs_the_session_board_to_exist(self):
        result = self.sb("item", "missing", "a", '{"kind": "action"}')

        self.assertEqual(result.returncode, 1)
        self.assertIn("session missing has no board yet", result.stderr)

    def test_the_user_input_is_recorded_with_its_time(self):
        self.session("s1")
        self.item("s1", "pick", kind="decision", title="Pick one")

        self.hand_back("s1", "pick", answer="the second")

        user = self.board_item("s1", "pick")["user"]
        self.assertEqual(user["answer"], "the second")
        self.assertRegex(user["at"], r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$")

    def test_input_for_an_unknown_item_is_refused(self):
        self.session("s1")

        status, reply = self.http("POST", "/api/sessions/s1/items/nope/user", {"done": True})

        self.assertEqual((status, reply), (404, {"error": "no item nope on this board"}))

    def test_the_board_lists_every_session(self):
        self.session("s1")
        self.session("s2")

        self.assertEqual([session["id"] for session in self.api("GET", "board")["sessions"]], ["s1", "s2"])


class RequestGuards(BoardTestCase):
    def test_writes_must_be_json(self):
        status, reply = self.http("PATCH", "/api/sessions/s1", {"title": "t"}, {"Content-Type": "text/plain"})

        self.assertEqual((status, reply), (415, {"error": "send application/json"}))

    def test_a_watcher_that_does_not_name_itself_is_refused(self):
        for body in ({}, {"wait": 1}, {"watcher": ""}, {"watcher": 7, "start": True}):
            with self.subTest(body=body):
                status, reply = self.http("POST", "/api/sessions/s1/input", body)

                self.assertEqual((status, reply), (400, {"error": "name the watcher in `watcher`"}))

    def test_requests_under_another_host_name_are_refused(self):
        status, _ = self.http("GET", "/api/board", headers={"Host": f"evil.example:{self.port}"})

        self.assertEqual(status, 403)


class HandingBack(BoardTestCase):
    def setUp(self):
        super().setUp()
        self.session("s1")
        self.item("s1", "merge-pr-1", kind="action", title="Merge #1")
        self.item("s1", "pick-ttl", kind="decision", title="Pick a TTL")

    def test_a_done_action_is_reported(self):
        self.hand_back("s1", "merge-pr-1", done=True)

        self.assert_reports("s1", "merge-pr-1: done")

    def test_a_decision_is_reported_with_its_answer(self):
        self.hand_back("s1", "pick-ttl", answer='5 "minutes"')

        self.assert_reports("s1", 'pick-ttl: answer "5 \\"minutes\\""')

    def test_a_running_watcher_ends_when_the_user_hands_something_back(self):
        watcher = self.start_watcher("s1")
        self.assertIsNone(watcher.result(timeout=1))

        self.hand_back("s1", "merge-pr-1", done=True)

        self.assertEqual(watcher.result(), (0, "merge-pr-1: done\n", ""))

    def test_everything_handed_back_since_the_last_watcher_is_reported_at_once(self):
        self.hand_back("s1", "merge-pr-1", done=True)
        self.hand_back("s1", "pick-ttl", answer="5m")

        self.assert_reports("s1", "merge-pr-1: done", 'pick-ttl: answer "5m"')

    def test_a_waiting_watcher_is_answered_without_waiting_for_its_next_poll(self):
        watcher = self.start_listening_watcher("s1")

        self.hand_back("s1", "merge-pr-1", done=True)
        result = watcher.result()

        self.assertEqual(result, (0, "merge-pr-1: done\n", ""))
        # Measured on the server, between its two events, so that neither the start nor the end
        # of a process on a busy machine counts: a watcher that polled would take up to 2 s.
        [handed_back], [delivered] = self.events("handed_back"), self.events("delivered")
        taken = datetime.fromisoformat(delivered["at"]) - datetime.fromisoformat(handed_back["at"])
        self.assertLess(taken.total_seconds(), 1)

    def test_an_item_left_open_with_a_note_is_reported_again_only_when_the_user_changes_it(self):
        self.hand_back("s1", "pick-ttl", answer="5m")
        self.assert_reports("s1", 'pick-ttl: answer "5m"')
        self.item("s1", "pick-ttl", note="5m is too short for this cache")

        self.assert_keeps_watching("s1")

        self.hand_back("s1", "pick-ttl", answer="1h")
        self.assert_reports("s1", 'pick-ttl: answer "1h"')

    def test_a_second_hand_back_right_after_the_first_is_reported_too(self):
        self.hand_back("s1", "pick-ttl", answer="5m")
        self.assertEqual(self.claim("s1", {"watcher": "w1"})["handedBack"], [{"id": "pick-ttl", "answer": "5m"}])

        self.hand_back("s1", "pick-ttl", answer="1h")

        self.assertEqual(self.claim("s1", {"watcher": "w1"})["handedBack"], [{"id": "pick-ttl", "answer": "1h"}])

    def test_input_on_a_closed_item_is_not_reported(self):
        self.item("s1", "merge-pr-1", status="done")
        self.hand_back("s1", "merge-pr-1", done=True)

        self.assert_keeps_watching("s1")

    def test_an_unchecked_action_is_not_reported(self):
        self.hand_back("s1", "merge-pr-1", done=False)

        self.assert_keeps_watching("s1")

    def test_the_watcher_ends_when_nothing_is_left_to_watch(self):
        self.item("s1", "merge-pr-1", status="done")
        self.item("s1", "pick-ttl", status="dropped")

        self.assert_reports("s1", "nothing left to watch")

    def test_a_watcher_that_asks_for_no_wait_is_answered_at_once(self):
        asked = time.monotonic()

        reply = self.claim("s1", {"watcher": "w1", "start": True})

        self.assertEqual(reply, {"handedBack": [], "requests": [], "watching": 2})
        self.assertLess(time.monotonic() - asked, AT_ONCE_SECONDS)

    def test_a_held_request_is_answered_with_nothing_once_its_wait_is_over(self):
        asked = time.monotonic()

        reply = self.claim("s1", {"watcher": "w1", "start": True, "wait": 0.5})

        self.assertEqual(reply, {"handedBack": [], "requests": [], "watching": 2, "wait": 0.5})
        self.assertGreaterEqual(time.monotonic() - asked, 0.5)

    def test_watching_a_session_without_a_board_fails(self):
        status, out, err = self.watch("missing")

        self.assertEqual((status, out), (1, ""))
        self.assertIn("session missing has no board yet", err)


class AnAgentMarkingAnActionDone(BoardTestCase):
    """An agent the user gave an item's task to, which is not the session of the board."""

    def setUp(self):
        super().setUp()
        self.session("s1")
        self.item("s1", "rotate-key", kind="action", title="Rotate the API key")
        self.item("s1", "pick-ttl", kind="decision", title="Pick a TTL")

    def test_the_session_of_the_board_is_woken_with_it_and_what_the_agent_did(self):
        watcher = self.start_listening_watcher("s1")

        out = self.sb_ok("done", "s1", "rotate-key", 'rotated it, the "old" one is revoked')

        self.assertIn("rotate-key is marked done", out)
        self.assertEqual(
            watcher.result(), (0, 'rotate-key: done by an agent "rotated it, the \\"old\\" one is revoked"\n', "")
        )

    def test_it_is_reported_without_a_note_when_the_agent_gave_none(self):
        self.sb_ok("done", "s1", "rotate-key")

        self.assert_reports("s1", "rotate-key: done by an agent")

    def test_the_page_can_tell_it_from_a_tick_of_the_user(self):
        self.sb_ok("done", "s1", "rotate-key", "rotated")

        user = self.page_item("s1", "rotate-key")["user"]
        self.assertEqual((user["done"], user["by"], user["note"]), (True, "agent", "rotated"))
        self.assertEqual(self.page_session("s1")["needsYou"], 1)

    def test_it_leaves_the_item_open_for_its_session_to_close(self):
        self.sb_ok("done", "s1", "rotate-key")

        item = self.board_item("s1", "rotate-key")
        self.assertEqual((item["status"], item["pending"]), ("open", True))

    def test_a_later_tick_of_the_user_is_theirs_alone(self):
        self.sb_ok("done", "s1", "rotate-key", "rotated")

        self.hand_back("s1", "rotate-key", done=True)

        self.assertEqual(set(self.page_item("s1", "rotate-key")["user"]), {"done", "at", "seq"})
        self.assert_reports("s1", "rotate-key: done")

    def test_it_is_logged_as_handed_back_by_an_agent(self):
        self.sb_ok("done", "s1", "rotate-key")

        [handed_back] = self.events("handed_back")
        self.assertEqual((handed_back["item"], handed_back["by"]), ("rotate-key", "agent"))

    def test_a_decision_cannot_be_marked_done(self):
        result = self.sb("done", "s1", "pick-ttl")

        self.assertEqual(result.returncode, 1)
        self.assertIn("item pick-ttl is no action", result.stderr)
        self.assertNotIn("user", self.board_item("s1", "pick-ttl"))

    def test_a_closed_item_is_refused(self):
        self.item("s1", "rotate-key", status="dropped")

        result = self.sb("done", "s1", "rotate-key")

        self.assertEqual(result.returncode, 1)
        self.assertIn("item rotate-key is already dropped", result.stderr)

    def test_an_unknown_item_is_refused(self):
        result = self.sb("done", "s1", "nope")

        self.assertEqual(result.returncode, 1)
        self.assertIn("no item nope on this board", result.stderr)


class Listening(BoardTestCase):
    def setUp(self):
        super().setUp()
        self.session("s1")
        self.item("s1", "merge-pr-1", kind="action", title="Merge #1")

    def test_a_session_listens_while_its_watcher_waits(self):
        self.assertIs(self.show("s1")["listening"], False)

        self.start_listening_watcher("s1")
        time.sleep(1)

        self.assertIs(self.show("s1")["listening"], True)

    def test_a_session_stops_listening_when_its_watcher_reports(self):
        watcher = self.start_listening_watcher("s1")

        self.hand_back("s1", "merge-pr-1", done=True)
        watcher.result()

        self.assertTrue(self.wait_until(lambda: not self.show("s1")["listening"], timeout=1))

    def test_a_session_stops_listening_when_its_watcher_is_killed(self):
        watcher = self.start_listening_watcher("s1")

        watcher.kill()

        self.assertTrue(self.wait_until(lambda: not self.show("s1")["listening"], timeout=3))

    def test_a_terminated_watcher_ends_without_waiting_for_the_request_it_holds(self):
        watcher = self.start_listening_watcher("s1")

        terminated = time.monotonic()
        watcher.stop()

        # The server would hold the request for 25 s more.
        self.assertLess(time.monotonic() - terminated, 5)

    def test_a_session_whose_watcher_has_just_reported_does_not_count_as_unwatched(self):
        watcher = self.start_listening_watcher("s1")
        self.hand_back("s1", "merge-pr-1", done=True)
        watcher.result()
        self.assertTrue(self.wait_until(lambda: not self.page_session("s1")["listening"]))

        self.assertIs(self.page_session("s1")["unwatched"], False)


class Lifelines(BoardTestCase):
    """What marks a session's Claude Code as running."""

    def claude_code(self):
        """A process that stands in for the Claude Code of a session."""
        process = subprocess.Popen(["sleep", "60"])
        self.addCleanup(process.wait)
        self.addCleanup(process.kill)
        return process

    def test_a_session_command_marks_the_session_as_running_until_its_claude_code_exits(self):
        claude_code = self.claude_code()
        self.env |= {"SESSION_BOARD_LIFELINE": "on", "CLAUDE_PID": str(claude_code.pid)}

        self.session("s1")
        self.assertTrue(self.wait_until(lambda: self.page_session("s1")["live"]))
        # Under a Claude Code the lifeline follows that one instead, which outlives the test.
        self.make_ended("s1")

        self.assertTrue(self.wait_until(lambda: not self.page_session("s1")["live"]))

    def test_a_command_of_a_caller_that_is_no_session_marks_none_as_running(self):
        self.env |= {"SESSION_BOARD_LIFELINE": "off", "CLAUDE_PID": str(self.claude_code().pid)}

        self.session("s1")
        time.sleep(1)

        self.assertIs(self.page_session("s1")["live"], False)

    def test_a_lifeline_does_not_bring_back_a_state_directory_that_is_gone(self):
        gone = self.state / "removed"

        result = subprocess.run(
            [CLI, "lifeline", "s1", str(self.claude_code().pid)],
            env=self.env | {"SESSION_BOARD_STATE": str(gone)},
            capture_output=True,
            timeout=10,
        )

        self.assertEqual(result.returncode, 0)
        self.assertFalse(gone.exists())


class ASessionLongWithoutAWatcher(BoardTestCase):
    UNWATCHED_AFTER_SECONDS = 1
    extra_env = {"SESSION_BOARD_UNWATCHED_AFTER_SECONDS": str(UNWATCHED_AFTER_SECONDS)}

    def setUp(self):
        super().setUp()
        self.session("s1")
        self.item("s1", "merge-pr-1", kind="action", title="Merge #1")

    def test_counts_as_unwatched(self):
        watcher = self.start_listening_watcher("s1")
        watcher.stop()

        self.assertTrue(self.wait_until(lambda: self.page_session("s1")["unwatched"]))

    def test_does_not_while_its_watcher_waits(self):
        self.start_listening_watcher("s1")
        time.sleep(self.UNWATCHED_AFTER_SECONDS + 1)

        self.assertIs(self.page_session("s1")["unwatched"], False)


class AReplyThatIsNoJson(BoardTestCase):
    """A watcher whose requests are answered by something other than the board server."""

    def setUp(self):
        super().setUp()
        self.server.terminate()
        self.server.wait()
        test = self
        self.asked = []

        class Stranger(BaseHTTPRequestHandler):
            def log_message(self, *_args):
                pass

            def answer(self, body):
                self.send_response(200)
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def do_GET(self):
                self.answer(b'{"service": "session-board"}')

            def do_POST(self):
                self.rfile.read(int(self.headers.get("Content-Length") or 0))
                test.asked.append(self.path)
                self.answer(b"<html>not the board</html>")

        stranger = ThreadingHTTPServer(("127.0.0.1", self.port), Stranger)
        threading.Thread(target=stranger.serve_forever, daemon=True).start()
        self.addCleanup(self.sb, "stop")
        self.addCleanup(stranger.server_close)
        self.addCleanup(stranger.shutdown)
        # Before the port is free again, so that no watcher starts a board server on it.
        self.addCleanup(lambda: [watcher.kill() for watcher in self.watchers])

    def test_the_watcher_pauses_between_its_tries(self):
        self.start_watcher("s1")
        time.sleep(IDLE_SECONDS)

        # One try at once and one after each pause of 1 s and 2 s, where a watcher that does not
        # pause makes dozens.
        self.assertIn(len(self.asked), range(1, 5))


class DeployRequests(BoardTestCase):
    def test_a_request_lands_on_the_listening_hub_and_its_watcher_reports_it(self):
        hub = self.make_hub()

        status, reply = self.request_deploy(pull_url("acme-garden-search", 412))

        self.assertEqual(status, 200)
        self.assertEqual((reply["session"], reply["hubListening"]), ("hub", True))
        item = self.board_item("hub", "deploy-acme-garden-search-412")
        self.assertEqual(
            {key: item[key] for key in ("kind", "repo", "number", "url", "status", "deployState")},
            {
                "kind": "deploy",
                "repo": "acme-garden-search",
                "number": 412,
                "url": pull_url("acme-garden-search", 412),
                "status": "open",
                "deployState": "requested",
            },
        )
        self.assertEqual(
            hub.result(), (0, f"deploy-acme-garden-search-412: requested {pull_url('acme-garden-search', 412)}\n", "")
        )

    def test_a_pull_request_url_with_a_path_after_the_number_is_taken(self):
        self.make_hub()

        status, reply = self.request_deploy(pull_url() + "/files?w=1")

        self.assertEqual(status, 200)
        self.assertEqual(reply["item"]["url"], pull_url())

    def test_a_request_goes_to_the_listening_hub_written_to_last(self):
        self.make_hub("hub-a")
        self.make_hub("hub-b")
        self.session("hub-a", now="still here")

        _, reply = self.request_deploy(pull_url())

        self.assertEqual(reply["session"], "hub-a")

    def test_a_request_goes_to_a_hub_that_listens_before_one_between_two_watchers(self):
        self.make_hub("hub-b")
        self.make_hub_between_watchers("hub-a")
        self.session("hub-a", now="written to last")

        _, reply = self.request_deploy(pull_url())

        self.assertEqual(reply["session"], "hub-b")

    def test_a_request_is_taken_while_the_hub_handles_what_its_watcher_reported(self):
        hub = self.make_hub()
        self.request_deploy(pull_url("acme-garden-search", 1))
        self.assertEqual(
            hub.result(), (0, f"deploy-acme-garden-search-1: requested {pull_url('acme-garden-search', 1)}\n", "")
        )
        self.wait_for_events("watcher_ended")

        status, reply = self.request_deploy(pull_url("acme-garden-search", 2))

        self.assertEqual((status, reply["session"], reply["hubListening"]), (200, "hub", True))

    def test_a_request_is_refused_once_a_hub_between_two_watchers_has_ended(self):
        self.make_hub_between_watchers()
        self.make_ended("hub")

        self.assertEqual(self.request_deploy(pull_url())[0], 503)

    def test_the_status_names_the_deployment_written_to_last_when_two_boards_hold_the_pull_request(self):
        self.make_hub("hub-b")
        self.make_hub("hub-a")
        self.item("hub-b", "deploy-acme-garden-search-412", kind="deploy", url=pull_url(), deployState="failed")
        self.item("hub-a", "deploy-acme-garden-search-412", kind="deploy", url=pull_url(), deployState="deploying")

        _, reply = self.http("GET", "/api/deploy-requests?url=" + pull_url())

        self.assertEqual((reply["session"], reply["item"]["deployState"]), ("hub-a", "deploying"))

    def test_a_request_is_refused_once_the_hub_watcher_was_stopped(self):
        self.session("hub", acceptsDeployRequests=True)
        watcher = self.start_listening_watcher("hub")
        watcher.stop()
        self.wait_for_events("watcher_ended")

        self.assertEqual(self.request_deploy(pull_url())[0], 503)

    def test_a_request_is_refused_without_a_hub(self):
        self.session("s1")

        status, reply = self.request_deploy(pull_url())

        self.assertEqual(status, 503)
        self.assertIn("no deploy hub is listening", reply["error"])

    def test_a_request_is_refused_while_no_watcher_of_the_hub_has_asked_for_input(self):
        self.session("hub", acceptsDeployRequests=True)

        self.assertEqual(self.request_deploy(pull_url())[0], 503)

    def test_a_request_is_refused_by_an_archived_hub(self):
        self.make_hub()
        self.api("POST", "sessions/hub/archived", {"archived": True})

        self.assertEqual(self.request_deploy(pull_url())[0], 503)

    def test_a_request_for_another_owner_is_refused(self):
        self.make_hub()

        status, reply = self.request_deploy(pull_url(owner="someone-else"))

        self.assertEqual(status, 403)
        self.assertIn("someone-else", reply["error"])

    def test_a_request_for_something_other_than_a_pull_request_is_refused(self):
        self.make_hub()

        for url in ("https://github.com/acmegroup/repo/issues/3", "not a url", None):
            with self.subTest(url=url):
                self.assertEqual(self.request_deploy(url)[0], 400)

    def test_a_second_request_while_the_deployment_is_under_way_changes_nothing(self):
        self.make_hub()
        self.request_deploy(pull_url())
        self.item("hub", "deploy-acme-garden-search-412", deployState="deploying")
        before = self.board_item("hub", "deploy-acme-garden-search-412")

        status, reply = self.request_deploy(pull_url())

        self.assertEqual(status, 200)
        self.assertEqual(reply["item"]["deployState"], "deploying")
        self.assertEqual(self.board_item("hub", "deploy-acme-garden-search-412"), before)

    def test_a_pull_request_whose_deployment_failed_can_be_requested_again(self):
        self.make_hub()
        self.request_deploy(pull_url())
        self.item("hub", "deploy-acme-garden-search-412", deployState="failed")

        _, reply = self.request_deploy(pull_url())

        self.assertEqual(reply["item"]["deployState"], "requested")

    def test_the_status_of_a_requested_deployment_can_be_read(self):
        self.make_hub()
        self.request_deploy(pull_url())

        status, reply = self.http("GET", "/api/deploy-requests?url=" + pull_url())

        self.assertEqual(status, 200)
        self.assertEqual((reply["session"], reply["item"]["deployState"]), ("hub", "requested"))

    def test_a_hub_keeps_watching_with_no_open_items(self):
        hub = self.make_hub()

        self.assertIsNone(hub.result(IDLE_SECONDS), "the watcher ended although there was nothing to report")


class ARequestLeftOnAHubThatNoLongerTakesRequests(BoardTestCase):
    ITEM = "deploy-acme-garden-search-412"

    def deployments(self):
        """(session, deployState, status) of the pull request's item on every board that has one."""
        return sorted(
            (session["id"], item["deployState"], item["status"])
            for session in self.api("GET", "board")["sessions"]
            for item in session["items"]
            if item["id"] == self.ITEM
        )

    def test_is_taken_over_by_the_listening_hub_once_its_own_has_ended(self):
        old = self.make_hub("old")
        self.request_deploy(pull_url())
        old.result()
        self.wait_for_events("watcher_ended")
        self.make_ended("old")
        self.make_hub("new")

        status, reply = self.request_deploy(pull_url())

        self.assertEqual((status, reply["session"], reply["item"]["deployState"]), (200, "new", "requested"))
        self.assertEqual(
            self.deployments(), [("new", "requested", "open"), ("old", "cancelled", "dropped")]
        )

    def test_is_taken_over_when_its_running_hub_was_never_told_of_it(self):
        self.make_hub_that_was_answered("old")
        self.request_deploy(pull_url())
        self.api("POST", "sessions/old/archived", {"archived": True})
        self.make_hub("new")

        _, reply = self.request_deploy(pull_url())

        self.assertEqual(reply["session"], "new")
        self.assertEqual(
            self.deployments(), [("new", "requested", "open"), ("old", "cancelled", "dropped")]
        )

    def test_stays_with_a_running_hub_that_was_told_of_it(self):
        old = self.make_hub("old")
        self.request_deploy(pull_url())
        old.result()
        self.wait_for_events("watcher_ended")
        self.api("POST", "sessions/old/archived", {"archived": True})
        self.make_hub("new")

        status, reply = self.request_deploy(pull_url())

        self.assertEqual((status, reply["session"]), (200, "old"))
        self.assertEqual(self.deployments(), [("old", "requested", "open")])

    def test_stays_with_a_running_hub_that_read_it_with_show(self):
        self.make_hub_that_was_answered("old")
        self.request_deploy(pull_url())
        self.show("old")
        self.api("POST", "sessions/old/archived", {"archived": True})
        self.make_hub("new")

        status, reply = self.request_deploy(pull_url())

        self.assertEqual((status, reply["session"]), (200, "old"))
        self.assertEqual(self.deployments(), [("old", "requested", "open")])

    def test_stays_as_it_is_while_no_other_hub_takes_requests(self):
        old = self.make_hub("old")
        self.request_deploy(pull_url())
        old.result()
        self.wait_for_events("watcher_ended")
        self.make_ended("old")

        status, reply = self.request_deploy(pull_url())

        self.assertEqual((status, reply["session"], reply["hubListening"]), (200, "old", False))
        self.assertEqual(self.deployments(), [("old", "requested", "open")])


if __name__ == "__main__":
    unittest.main()
