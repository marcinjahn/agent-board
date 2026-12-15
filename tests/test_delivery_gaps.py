"""How the user's input reaches a session when watchers, requests, the server or board files fail."""

import json
import os
import threading
import time
import unittest

from support import IDLE_SECONDS, NEVER_REDELIVER_SECONDS, REDELIVER_SECONDS, BoardTestCase, pull_url


class InputStaysPendingUntilTheSessionActs(BoardTestCase):
    def setUp(self):
        super().setUp()
        self.session("s1")
        self.item("s1", "merge-pr-1", kind="action", title="Merge #1")

    def claim_as(self, watcher):
        """What a newly started watcher of that name gets."""
        return self.claim("s1", {"watcher": watcher, "start": True})

    def test_a_hand_back_claimed_by_a_watcher_that_died_is_reported_by_the_next_watcher(self):
        self.hand_back("s1", "merge-pr-1", done=True)
        self.claim("s1", {"watcher": "died-before-the-session-acted"})

        self.assert_reports("s1", "merge-pr-1: done")

    def test_a_reported_hand_back_is_reported_again_until_the_session_writes_the_item(self):
        self.hand_back("s1", "merge-pr-1", done=True)
        self.assert_reports("s1", "merge-pr-1: done")

        self.assert_reports("s1", "merge-pr-1: done")

        self.item("s1", "merge-pr-1", status="done")
        self.assert_reports("s1", "nothing left to watch")

    def test_a_watcher_that_asks_again_after_a_report_is_given_it_again_as_the_same_delivery(self):
        self.hand_back("s1", "merge-pr-1", done=True)
        self.claim_as("w1")

        again = self.claim("s1", {"watcher": "w1"})

        self.assertEqual(again["handedBack"], [{"id": "merge-pr-1", "done": True}])
        self.assertEqual(self.page_item("s1", "merge-pr-1")["deliveries"], 1)

    def test_a_hand_back_shows_as_pending_until_the_session_writes_the_item(self):
        self.hand_back("s1", "merge-pr-1", done=True)
        self.claim_as("w1")

        item = self.board_item("s1", "merge-pr-1")
        self.assertEqual((item["pending"], item["deliveries"], item["unconfirmed"]), (True, 1, False))

        self.item("s1", "merge-pr-1", note="the PR is not merged yet")
        self.assertNotIn("pending", self.board_item("s1", "merge-pr-1"))

    def test_a_note_written_before_the_session_can_have_seen_the_hand_back_does_not_confirm_it(self):
        self.hand_back("s1", "merge-pr-1", done=True)

        self.item("s1", "merge-pr-1", note="the PR is not merged yet")

        self.assertIs(self.page_item("s1", "merge-pr-1")["pending"], True)
        self.assertEqual(self.claim_as("w1")["handedBack"], [{"id": "merge-pr-1", "done": True}])

    def test_a_note_does_not_confirm_an_answer_the_user_gave_after_the_one_the_session_saw(self):
        self.item("s1", "pick-ttl", kind="decision", title="Pick a TTL")
        self.hand_back("s1", "pick-ttl", answer="5m")
        self.woken_with("s1", "w1")
        self.hand_back("s1", "pick-ttl", answer="1h")

        self.item("s1", "pick-ttl", note="5m is too short for this cache")

        self.assertIs(self.page_item("s1", "pick-ttl")["pending"], True)
        self.assertEqual(self.claim_as("w2")["handedBack"], [{"id": "pick-ttl", "answer": "1h"}])

    def test_a_note_confirms_a_hand_back_the_session_read_with_show(self):
        self.hand_back("s1", "merge-pr-1", done=True)
        self.show("s1")

        self.item("s1", "merge-pr-1", note="the PR is not merged yet")

        self.assertNotIn("pending", self.page_item("s1", "merge-pr-1"))
        self.assertEqual(self.claim_as("w1")["handedBack"], [])
        self.assertEqual([event["seen"] for event in self.events("confirmed")], ["show"])

    def test_reading_the_board_without_show_does_not_count_as_the_session_having_seen_the_hand_back(self):
        self.hand_back("s1", "merge-pr-1", done=True)
        self.api("GET", "board")
        self.api("GET", "sessions/s1")

        self.item("s1", "merge-pr-1", note="the PR is not merged yet")

        self.assertIs(self.page_item("s1", "merge-pr-1")["pending"], True)

    def test_closing_the_item_confirms_a_hand_back_the_session_has_not_seen(self):
        self.hand_back("s1", "merge-pr-1", done=True)

        self.item("s1", "merge-pr-1", status="done")

        self.assertEqual([event["seen"] for event in self.events("confirmed")], [None])

    def test_a_write_to_another_item_does_not_confirm_the_hand_back(self):
        self.item("s1", "pick-ttl", kind="decision", title="Pick a TTL")
        self.hand_back("s1", "merge-pr-1", done=True)
        self.claim_as("w1")

        self.item("s1", "pick-ttl", why="changed")

        self.assertEqual(self.claim_as("w2")["handedBack"], [{"id": "merge-pr-1", "done": True}])

    def wake_as_often_as_the_server_does(self):
        """Wakes the session with the input it holds, each time once its time to confirm is over,
        until a watcher gets nothing. Returns what each watcher got."""
        reports = []
        while not reports or reports[-1]:
            reports.append(self.woken_with("s1", f"w{len(reports) + 1}")["handedBack"])
            time.sleep(REDELIVER_SECONDS + 0.1)
        return reports

    def test_a_hand_back_never_confirmed_wakes_the_session_three_times_and_then_shows_as_unconfirmed(self):
        self.hand_back("s1", "merge-pr-1", done=True)

        reports = self.wake_as_often_as_the_server_does()

        self.assertEqual(reports, [[{"id": "merge-pr-1", "done": True}]] * 3 + [[]])
        board = self.page_session("s1")
        self.assertEqual(board["unconfirmed"], 1)
        self.assertEqual(
            [(item["pending"], item["deliveries"], item["unconfirmed"]) for item in board["items"]], [(True, 3, True)]
        )

    def test_a_report_that_did_not_wake_the_session_does_not_count_towards_unconfirmed(self):
        self.hand_back("s1", "merge-pr-1", done=True)

        reports = [self.claim_as(f"died-{number}")["handedBack"] for number in range(1, 6)]

        self.assertEqual(reports, [[{"id": "merge-pr-1", "done": True}]] * 5)
        item = self.page_item("s1", "merge-pr-1")
        self.assertEqual((item["deliveries"], item["unconfirmed"]), (1, False))

    def test_new_input_on_an_unconfirmed_item_is_reported_again(self):
        self.item("s1", "pick-ttl", kind="decision", title="Pick a TTL")
        self.hand_back("s1", "pick-ttl", answer="5m")
        self.wake_as_often_as_the_server_does()
        self.assertEqual(self.page_session("s1")["unconfirmed"], 1)

        self.hand_back("s1", "pick-ttl", answer="1h")

        self.assertEqual(self.claim_as("w4")["handedBack"], [{"id": "pick-ttl", "answer": "1h"}])
        self.assertEqual(self.show("s1")["unconfirmed"], 0)

    def test_a_deploy_request_stays_pending_while_the_hub_writes_the_item_but_leaves_it_requested(self):
        hub = self.make_hub()
        self.request_deploy(pull_url())
        hub.result()

        self.item("hub", "deploy-acme-garden-search-412", title="Cache plant names")

        self.assertIs(self.board_item("hub", "deploy-acme-garden-search-412")["pending"], True)
        self.assert_reports("hub", f"deploy-acme-garden-search-412: requested {pull_url()}")

    def test_a_deploy_request_claimed_by_a_watcher_that_died_is_reported_until_it_leaves_requested(self):
        self.make_hub_that_was_answered()
        self.request_deploy(pull_url())
        self.claim("hub", {"watcher": "died-before-the-session-acted", "start": True})

        self.assert_reports("hub", f"deploy-acme-garden-search-412: requested {pull_url()}")

        self.item("hub", "deploy-acme-garden-search-412", deployState="merging")
        self.assert_keeps_watching("hub")


class ASessionWokenWithInput(BoardTestCase):
    """What the session's next watcher gets while the session has yet to confirm the input."""

    extra_env = {"SESSION_BOARD_REDELIVER_AFTER_SECONDS": str(NEVER_REDELIVER_SECONDS)}

    def setUp(self):
        super().setUp()
        self.session("s1")
        self.item("s1", "merge-pr-1", kind="action", title="Merge #1")

    def test_is_not_woken_with_it_again_by_the_watcher_it_starts_next(self):
        self.hand_back("s1", "merge-pr-1", done=True)
        self.assert_reports("s1", "merge-pr-1: done")
        self.wait_for_events("watcher_ended")

        self.assert_keeps_watching("s1")

        item = self.page_item("s1", "merge-pr-1")
        self.assertEqual((item["pending"], item["deliveries"], item["unconfirmed"]), (True, 1, False))

    def test_a_hub_is_told_of_a_deploy_request_once_while_it_handles_it(self):
        hub = self.make_hub()
        self.request_deploy(pull_url())
        self.assertEqual(hub.result(), (0, f"deploy-acme-garden-search-412: requested {pull_url()}\n", ""))
        self.wait_for_events("watcher_ended")

        for _ in range(3):
            self.assert_keeps_watching("hub")

        item = self.page_item("hub", "deploy-acme-garden-search-412")
        self.assertEqual((item["deliveries"], item["unconfirmed"]), (1, False))
        self.assertEqual(len(self.events("delivered")), 1)

    def test_is_woken_at_once_when_the_watcher_that_had_the_input_ended_without_reporting_it(self):
        for reason in ("signal", "superseded", "error"):
            with self.subTest(reason=reason):
                self.hand_back("s1", "merge-pr-1", done=True)
                self.claim("s1", {"watcher": f"ended-by-{reason}", "start": True})
                self.end_watcher("s1", f"ended-by-{reason}", reason)

                next_watcher = self.woken_with("s1", f"after-{reason}")

                self.assertEqual(next_watcher["handedBack"], [{"id": "merge-pr-1", "done": True}])
                self.assertEqual(self.page_item("s1", "merge-pr-1")["deliveries"], 1)

    def test_is_woken_at_once_when_the_watcher_that_had_the_input_vanished(self):
        self.hand_back("s1", "merge-pr-1", done=True)
        self.claim("s1", {"watcher": "killed", "start": True})

        next_watcher = self.claim("s1", {"watcher": "w2", "start": True})

        self.assertEqual(next_watcher["handedBack"], [{"id": "merge-pr-1", "done": True}])
        self.assertEqual(self.page_item("s1", "merge-pr-1")["deliveries"], 1)

    def test_shows_as_delivered_and_not_as_unconfirmed_while_it_has_its_time_to_confirm(self):
        self.hand_back("s1", "merge-pr-1", done=True)
        self.woken_with("s1", "w1")

        item = self.page_item("s1", "merge-pr-1")

        self.assertEqual(
            (item["pending"], item["deliveries"], item["woken"], item["unconfirmed"]), (True, 1, True, False)
        )

    def test_does_not_show_as_woken_while_the_watcher_that_has_the_input_has_not_ended_with_it(self):
        self.hand_back("s1", "merge-pr-1", done=True)
        self.claim("s1", {"watcher": "w1", "start": True})

        item = self.page_item("s1", "merge-pr-1")

        self.assertEqual((item["deliveries"], item["woken"]), (1, False))


class ANewWatcherSupersedesTheOld(BoardTestCase):
    def setUp(self):
        super().setUp()
        self.session("s1")
        self.item("s1", "merge-pr-1", kind="action", title="Merge #1")

    def test_the_older_watcher_ends_quietly_and_the_newer_one_reports(self):
        older = self.start_listening_watcher("s1")

        newer = self.start_watcher("s1")
        ended = older.result()
        self.hand_back("s1", "merge-pr-1", done=True)

        self.assertEqual(ended, (0, "superseded by a newer watcher\n", ""))
        self.assertEqual(newer.result(), (0, "merge-pr-1: done\n", ""))

    def test_the_older_watcher_reports_nothing_that_was_handed_back_before_it_noticed(self):
        self.claim("s1", {"watcher": "older", "start": True})
        self.claim("s1", {"watcher": "newer", "start": True})
        self.hand_back("s1", "merge-pr-1", done=True)

        reply = self.claim("s1", {"watcher": "older", "wait": 5})

        self.assertEqual((reply["superseded"], reply["handedBack"]), (True, []))
        self.assertEqual(self.claim("s1", {"watcher": "newer"})["handedBack"], [{"id": "merge-pr-1", "done": True}])

    def test_a_replaced_watcher_that_starts_again_does_not_take_the_session_back(self):
        self.claim("s1", {"watcher": "older", "start": True})
        self.claim("s1", {"watcher": "newer", "start": True})
        self.hand_back("s1", "merge-pr-1", done=True)

        reply = self.claim("s1", {"watcher": "older", "start": True})

        self.assertEqual((reply["superseded"], reply["handedBack"]), (True, []))
        self.assertEqual(self.claim("s1", {"watcher": "newer"})["handedBack"], [{"id": "merge-pr-1", "done": True}])

    def test_a_start_that_arrives_twice_keeps_the_watcher(self):
        self.claim("s1", {"watcher": "w1", "start": True})
        self.hand_back("s1", "merge-pr-1", done=True)

        reply = self.claim("s1", {"watcher": "w1", "start": True})

        self.assertEqual(reply["handedBack"], [{"id": "merge-pr-1", "done": True}])

    def test_the_session_keeps_listening(self):
        older = self.start_listening_watcher("s1")
        self.start_watcher("s1")
        older.result()
        self.wait_for_events("watcher_ended")
        time.sleep(0.5)

        self.assertIs(self.show("s1")["listening"], True)


class OneUnreadableBoard(BoardTestCase):
    def setUp(self):
        super().setUp()
        self.session("s1")
        self.board_file("broken").write_text("{not json")

    def test_the_board_lists_the_other_sessions(self):
        status, reply = self.http("GET", "/api/board")

        self.assertEqual(status, 200)
        self.assertIn("s1", [session["id"] for session in reply["sessions"]])

    def test_the_board_names_it_as_unreadable(self):
        reply = self.api("GET", "board")

        [unreadable] = reply["unreadable"]
        self.assertEqual(unreadable["id"], "broken")
        self.assertIn("Expecting property name", unreadable["error"])
        self.assertNotIn("broken", [session["id"] for session in reply["sessions"]])

    def test_it_is_logged_once_however_often_it_is_read(self):
        for _ in range(3):
            self.api("GET", "board")

        self.assertEqual(self.server_log.read_text().count("cannot read"), 1)

    def test_a_deploy_request_reaches_the_hub(self):
        self.make_hub()

        status, reply = self.request_deploy(pull_url())

        self.assertEqual((status, reply and reply["session"]), (200, "hub"))

    def test_a_request_about_it_gets_an_error_reply(self):
        status, reply = self.http("GET", "/api/sessions/broken")

        self.assertEqual(status, 500)
        self.assertIn("error", reply)

    def test_a_write_of_its_session_is_refused_and_leaves_the_file_as_it_is(self):
        result = self.sb("session", "broken", '{"title": "t"}')

        self.assertEqual(result.returncode, 1)
        self.assertIn("could not be read", result.stderr)
        self.assertEqual(self.board_file("broken").read_text(), "{not json")

    def test_a_held_request_that_finds_its_board_unreadable_gets_an_error_reply(self):
        self.item("s1", "merge-pr-1", kind="action", title="Merge #1")
        board = self.board_file("s1").read_text()
        replies = []
        held = threading.Thread(
            target=lambda: replies.append(
                self.http("POST", "/api/sessions/s1/input", {"watcher": "w1", "start": True, "wait": 2})
            )
        )
        held.start()
        self.assertTrue(self.wait_until(lambda: self.show("s1")["listening"]))

        self.board_file("s1").write_text("{not json")
        held.join()
        self.board_file("s1").write_text(board)

        [(status, reply)] = replies
        self.assertEqual(status, 500)
        self.assertIn("the board of session s1 could not be read", reply["error"])


class ABoardThatCannotBeShown(BoardTestCase):
    def setUp(self):
        super().setUp()
        self.session("s1")
        self.session("odd")
        self.item("odd", "merge-pr-1", kind="action", title="Merge #1")
        board = json.loads(self.board_file("odd").read_text())
        board["items"]["merge-pr-1"]["user"] = "not an object"
        self.board_file("odd").write_text(json.dumps(board))

    def test_a_request_about_it_gets_an_error_reply_and_the_failure_is_logged(self):
        status, reply = self.http("GET", "/api/sessions/odd")

        self.assertEqual(status, 500)
        self.assertIn("error", reply)
        self.assertIn("Traceback", self.server_log.read_text())

    def test_the_board_lists_it_as_unreadable_beside_the_other_sessions(self):
        reply = self.api("GET", "board")

        self.assertEqual([session["id"] for session in reply["sessions"]], ["s1"])
        self.assertEqual([board["id"] for board in reply["unreadable"]], ["odd"])


class AFailedRequest(BoardTestCase):
    def setUp(self):
        super().setUp()
        self.session("s1")
        self.item("s1", "merge-pr-1", kind="action", title="Merge #1")
        # A watcher that finds the server down starts one of its own.
        self.addCleanup(self.sb, "stop")

    def test_the_watcher_keeps_watching_and_reports_later_input(self):
        board = self.board_file("s1").read_text()
        self.board_file("s1").write_text("{not json")
        watcher = self.start_watcher("s1")
        self.assertTrue(self.wait_until(lambda: "cannot read" in self.server_log.read_text()))

        time.sleep(IDLE_SECONDS)
        self.board_file("s1").write_text(board)
        self.hand_back("s1", "merge-pr-1", done=True)

        self.assertEqual(watcher.result(), (0, "merge-pr-1: done\n", ""))

    def test_the_watcher_keeps_watching_across_a_server_restart(self):
        watcher = self.start_listening_watcher("s1")

        self.server.terminate()
        self.server.wait()
        self.start_server()
        self.hand_back("s1", "merge-pr-1", done=True)

        self.assertEqual(watcher.result(), (0, "merge-pr-1: done\n", ""))

    def test_an_error_the_watcher_cannot_outwait_ends_it_at_once(self):
        self.board_file("s1").unlink()

        status, _, err = self.watch("s1")

        self.assertEqual(status, 1)
        self.assertIn("session s1 has no board yet", err)
        self.assertNotIn("tried", err)


class TheFilesOfAWatcher(BoardTestCase):
    """Each watcher keeps the server's answers in a directory of its own under the state directory."""

    def setUp(self):
        super().setUp()
        self.session("s1")
        self.item("s1", "merge-pr-1", kind="action", title="Merge #1")

    def directories(self):
        return sorted((self.state / "watchers").iterdir())

    def test_are_removed_when_it_ends(self):
        watcher = self.start_listening_watcher("s1")
        self.assertEqual(len(self.directories()), 1)

        watcher.stop()

        self.assertEqual(self.directories(), [])

    def test_are_removed_by_a_later_watcher_long_after_it_was_killed(self):
        self.start_listening_watcher("s1").kill()
        [left] = self.directories()
        long_ago = time.time() - 2 * 3600
        os.utime(left, (long_ago, long_ago))

        self.start_watcher("s1")

        self.assertTrue(self.wait_until(lambda: left not in self.directories()))

    def test_are_kept_by_a_later_watcher_while_it_may_still_run(self):
        self.start_listening_watcher("s1").kill()
        [left] = self.directories()

        self.start_watcher("s1")

        self.assertTrue(self.wait_until(lambda: len(self.directories()) == 2))
        self.wait_for_events("watcher_started", 2)
        self.assertIn(left, self.directories())


class TheServerLog(BoardTestCase):
    def setUp(self):
        super().setUp()
        self.server.terminate()
        self.server.wait()
        self.addCleanup(self.sb, "stop")

    def test_keeps_earlier_runs_when_the_server_starts(self):
        self.server_log.write_text("from an earlier run\n")

        self.sb_ok("start")

        self.assertTrue(self.server_log.read_text().startswith("from an earlier run\n"))

    def test_moves_into_one_previous_generation_once_full(self):
        earlier = "from an earlier run\n" * 60000
        self.server_log.write_text(earlier)

        self.sb_ok("start")

        self.assertEqual(self.server_log.with_name("server.log.1").read_text(), earlier)
        self.assertNotIn("from an earlier run", self.server_log.read_text())


if __name__ == "__main__":
    unittest.main()
