"""The event log that measures how the user's input reaches the sessions, and `session-board stats`."""

import json
import signal
import time
import unittest

from support import BoardTestCase, pull_url


class InputEvents(BoardTestCase):
    def setUp(self):
        super().setUp()
        self.session("s1")
        self.item("s1", "pick-ttl", kind="decision", title="Pick a TTL")

    def test_a_hand_back_and_its_delivery_are_recorded_under_the_same_reference(self):
        self.hand_back("s1", "pick-ttl", answer="5m")
        self.assert_reports("s1", 'pick-ttl: answer "5m"')

        [handed_back] = self.events("handed_back")
        [delivered] = self.events("delivered")
        [started] = self.events("watcher_started")
        ref = self.board_item("s1", "pick-ttl")["user"]["seq"]
        self.assertEqual(
            handed_back | {"at": None},
            {"at": None, "event": "handed_back", "session": "s1", "item": "pick-ttl", "ref": ref, "kind": "decision"},
        )
        self.assertEqual(
            delivered | {"at": None},
            {
                "at": None,
                "event": "delivered",
                "session": "s1",
                "item": "pick-ttl",
                "ref": ref,
                "input": "hand_back",
                "watcher": started["watcher"],
            },
        )
        self.assertLessEqual(handed_back["at"], delivered["at"])

    def test_two_hand_backs_on_one_item_have_references_of_their_own(self):
        self.hand_back("s1", "pick-ttl", answer="5m")
        self.hand_back("s1", "pick-ttl", answer="1h")

        first, second = self.events("handed_back")
        self.assertNotEqual(first["ref"], second["ref"])

    def test_the_write_that_confirms_a_hand_back_is_recorded_under_its_reference(self):
        self.hand_back("s1", "pick-ttl", answer="5m")
        self.claim("s1", {"watcher": "w1", "start": True})

        self.item("s1", "pick-ttl", note="5m is too short for this cache")
        self.item("s1", "pick-ttl", status="done")

        [confirmed] = self.events("confirmed")
        self.assertEqual(
            confirmed | {"at": None},
            {
                "at": None,
                "event": "confirmed",
                "session": "s1",
                "item": "pick-ttl",
                "ref": self.events("handed_back")[0]["ref"],
                "input": "hand_back",
                "deliveries": 1,
                "seen": "watcher",
            },
        )

    def test_input_that_hands_nothing_back_is_not_recorded(self):
        self.item("s1", "merge-pr-1", kind="action", title="Merge #1")

        self.hand_back("s1", "merge-pr-1", done=False)

        self.assertEqual(self.events("handed_back"), [])

    def test_a_reply_given_again_to_the_watcher_that_lost_it_is_recorded_apart_from_the_delivery(self):
        self.hand_back("s1", "pick-ttl", answer="5m")
        self.claim("s1", {"watcher": "w1", "start": True})

        self.claim("s1", {"watcher": "w1", "start": True})

        self.assertEqual([event["watcher"] for event in self.events("delivered")], ["w1"])
        self.assertEqual([event["watcher"] for event in self.events("delivered_again")], ["w1"])

    def test_times_are_recorded_to_the_millisecond(self):
        self.hand_back("s1", "pick-ttl", answer="5m")

        self.assertRegex(self.events("handed_back")[0]["at"], r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z$")


class TheEventLogCannotBeWritten(BoardTestCase):
    def setUp(self):
        super().setUp()
        (self.state / "events.jsonl").mkdir()

    def test_input_reaches_the_session_all_the_same(self):
        self.session("s1")
        self.item("s1", "pick-ttl", kind="decision", title="Pick a TTL")
        self.hand_back("s1", "pick-ttl", answer="5m")

        self.assert_reports("s1", 'pick-ttl: answer "5m"')

        self.item("s1", "pick-ttl", status="done")
        self.assertIn("cannot write", self.server_log.read_text())


class DeployRequestEvents(BoardTestCase):
    def test_every_deploy_request_is_recorded_with_its_outcome(self):
        hub = self.make_hub()
        self.request_deploy(pull_url())
        self.request_deploy(pull_url())
        self.request_deploy(pull_url(owner="someone-else"))
        self.assertEqual(hub.result(), (0, f"deploy-acme-garden-search-412: requested {pull_url()}\n", ""))

        requested = self.events("deploy_requested")
        self.assertEqual([event["outcome"] for event in requested], ["queued", "unchanged", "refused"])
        queued, _, refused = requested
        ref = self.board_item("hub", "deploy-acme-garden-search-412")["requestSeq"]
        self.assertEqual(
            (queued["session"], queued["item"], queued["ref"], queued["url"]),
            ("hub", "deploy-acme-garden-search-412", ref, pull_url()),
        )
        self.assertEqual((refused["status"], refused["url"]), (403, pull_url(owner="someone-else")))
        [delivered] = self.events("delivered")
        self.assertEqual((delivered["input"], delivered["ref"]), ("request", ref))

    def test_a_request_is_recorded_as_confirmed_when_the_hub_takes_it_out_of_requested(self):
        hub = self.make_hub()
        self.request_deploy(pull_url())
        hub.result()

        self.item("hub", "deploy-acme-garden-search-412", title="Cache plant names")
        self.item("hub", "deploy-acme-garden-search-412", deployState="merging")

        [confirmed] = self.events("confirmed")
        self.assertEqual(
            (confirmed["item"], confirmed["ref"], confirmed["input"]),
            ("deploy-acme-garden-search-412", self.events("deploy_requested")[0]["ref"], "request"),
        )

    def test_a_request_taken_over_from_a_hub_that_ended_is_recorded_as_withdrawn_there(self):
        old = self.make_hub("old")
        self.request_deploy(pull_url())
        old.result()
        self.wait_for_events("watcher_ended")
        self.make_ended("old")
        self.make_hub("new")

        self.request_deploy(pull_url())

        first, second = self.events("deploy_requested")
        [withdrawn] = self.events("deploy_request_withdrawn")
        self.assertEqual((withdrawn["session"], withdrawn["ref"]), ("old", first["ref"]))
        self.assertEqual((second["session"], second["outcome"]), ("new", "queued"))


class WatcherEndReasons(BoardTestCase):
    def setUp(self):
        super().setUp()
        self.session("s1")
        self.item("s1", "merge-pr-1", kind="action", title="Merge #1")

    def end_of_only_watcher(self):
        [started] = self.events("watcher_started")
        [ended] = self.wait_for_events("watcher_ended")
        self.assertEqual((ended["session"], ended["watcher"]), ("s1", started["watcher"]))
        return ended["reason"], ended["detail"]

    def test_a_hand_back(self):
        self.hand_back("s1", "merge-pr-1", done=True)
        self.watch("s1")

        self.assertEqual(self.end_of_only_watcher(), ("handed_back", "merge-pr-1"))

    def test_a_deploy_request(self):
        self.session("s1", acceptsDeployRequests=True)
        self.claim("s1")
        self.request_deploy(pull_url())
        self.watch("s1")

        self.assertEqual(self.end_of_only_watcher(), ("requested", "deploy-acme-garden-search-412"))

    def test_nothing_left_to_watch(self):
        self.item("s1", "merge-pr-1", status="done")
        self.watch("s1")

        self.assertEqual(self.end_of_only_watcher(), ("nothing_left", ""))

    def test_an_error_with_its_message(self):
        self.board_file("s1").unlink()
        self.watch("s1")

        reason, detail = self.end_of_only_watcher()
        self.assertEqual(reason, "error")
        self.assertIn("session s1 has no board yet", detail)

    def test_a_newer_watcher(self):
        older = self.start_listening_watcher("s1")
        self.start_watcher("s1")
        older.result()

        ended = self.wait_for_events("watcher_ended")

        self.assertEqual(
            [(event["watcher"], event["reason"]) for event in ended],
            [(self.events("watcher_started")[0]["watcher"], "superseded")],
        )

    def test_a_signal(self):
        watcher = self.start_watcher("s1")
        self.wait_for_events("watcher_started")

        watcher.stop(signal.SIGTERM)

        self.assertEqual(watcher.process.returncode, 128 + signal.SIGTERM)
        self.assertEqual(self.end_of_only_watcher(), ("signal", "TERM"))

    def test_an_unknown_reason_is_refused(self):
        status, _ = self.http("POST", "/api/sessions/s1/watchers/w1/ended", {"reason": "bored"})

        self.assertEqual(status, 400)


class Stats(BoardTestCase):
    def stats(self, *args):
        return json.loads(self.sb_ok("stats", *args))

    def test_latency_and_redeliveries_of_hand_backs(self):
        self.session("s1")
        self.item("s1", "a", kind="action", title="a")
        self.item("s1", "b", kind="action", title="b")
        self.item("s1", "c", kind="action", title="c")
        self.hand_back("s1", "a", done=True)
        self.hand_back("s1", "b", done=True)
        time.sleep(0.3)
        self.claim("s1")
        self.hand_back("s1", "c", done=True)

        hand_backs = self.stats()["handBacks"]

        self.assertEqual(
            {key: hand_backs[key] for key in ("count", "delivered", "notDelivered", "deliveredMoreThanOnce")},
            {"count": 3, "delivered": 2, "notDelivered": 1, "deliveredMoreThanOnce": 0},
        )
        self.assertGreaterEqual(hand_backs["latencySeconds"]["max"], 0.3)
        self.assertLessEqual(hand_backs["latencySeconds"]["p50"], hand_backs["latencySeconds"]["max"])

    def test_confirmations_of_hand_backs_and_their_latency(self):
        self.session("s1")
        for item_id in ("confirmed", "confirmed-unreported", "reported-only", "untouched"):
            self.item("s1", item_id, kind="action", title=item_id)
        self.hand_back("s1", "confirmed", done=True)
        self.hand_back("s1", "reported-only", done=True)
        self.claim("s1")
        self.hand_back("s1", "confirmed-unreported", done=True)
        self.hand_back("s1", "untouched", done=True)
        time.sleep(0.3)
        self.item("s1", "confirmed", status="done")
        self.item("s1", "confirmed-unreported", status="done")

        hand_backs = self.stats()["handBacks"]

        self.assertEqual((hand_backs["count"], hand_backs["confirmed"], hand_backs["unconfirmed"]), (4, 2, 1))
        self.assertGreaterEqual(hand_backs["confirmationLatencySeconds"]["max"], 0.3)

    def test_watcher_end_reasons_and_their_details(self):
        self.session("s1")
        self.item("s1", "a", kind="action", title="a")
        self.item("s1", "b", kind="action", title="b")
        self.hand_back("s1", "a", done=True)
        self.watch("s1")
        self.item("s1", "a", status="done")
        self.watch("missing")
        watcher = self.start_listening_watcher("s1")
        watcher.stop()
        self.wait_for_events("watcher_ended", 3)

        watchers = self.stats()["watchers"]

        self.assertEqual(watchers["started"], 3)
        self.assertEqual(watchers["endReasons"], {"handed_back": 1, "error": 1, "signal": 1})
        self.assertEqual(watchers["noEndRecorded"], 0)
        self.assertEqual(list(watchers["errors"]), ["session missing has no board yet; create it with `session-board session`"])
        self.assertEqual(watchers["signals"], {"TERM": 1})

    def test_deploy_request_outcomes(self):
        hub = self.make_hub()
        self.request_deploy(pull_url())
        self.request_deploy("not a url")
        hub.result()

        requests = self.stats()["deployRequests"]

        self.assertEqual(requests["outcomes"], {"queued": 1, "refused": 1})
        self.assertEqual((requests["count"], requests["delivered"]), (1, 1))

    def test_stats_of_one_session(self):
        for sid in ("s1", "s2"):
            self.session(sid)
            self.item(sid, "a", kind="action", title="a")
            self.hand_back(sid, "a", done=True)

        self.assertEqual(self.stats("s2")["handBacks"]["count"], 1)

    def test_an_empty_log(self):
        stats = self.stats()

        self.assertIsNone(stats["since"])
        self.assertEqual(stats["handBacks"]["count"], 0)
        self.assertIsNone(stats["handBacks"]["latencySeconds"])


class LogSize(BoardTestCase):
    FILLER_BYTES = 5 * 1024 * 1024

    def test_a_full_log_moves_to_one_previous_generation_which_stats_still_read(self):
        log = self.state / "events.jsonl"
        line = json.dumps({"at": "2026-01-01T00:00:00.000Z", "event": "watcher_started", "watcher": "old"}) + "\n"
        log.write_text(line * (self.FILLER_BYTES // len(line)))
        self.session("s1")
        self.item("s1", "a", kind="action", title="a")

        self.hand_back("s1", "a", done=True)
        self.hand_back("s1", "a", done=True)

        self.assertEqual(len(self.events()), 2)
        self.assertEqual(log.with_name("events.jsonl.1").stat().st_size // len(line), self.FILLER_BYTES // len(line))
        self.assertEqual(json.loads(self.sb_ok("stats"))["since"], "2026-01-01T00:00:00.000Z")


if __name__ == "__main__":
    unittest.main()
