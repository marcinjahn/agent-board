"""The desktop notification about input that a running session has not taken."""

import json
import os
import shutil
import stat
import tempfile
import time
import unittest
from pathlib import Path

from support import BoardTestCase

# The time of a hand-back is stored to the second, so it may count as up to a second older than it
# is: the threshold leaves a watcher two seconds at the least to take a hand-back first.
REMIND_AFTER_SECONDS = 3
# Long enough for the server to have looked at the boards several times past the threshold.
SETTLE_SECONDS = REMIND_AFTER_SECONDS + 3


class Reminders(BoardTestCase):
    remind_after_seconds = REMIND_AFTER_SECONDS

    def setUp(self):
        bin_dir = self.fake_notify_send()
        self.extra_env = {
            "SESSION_BOARD_REMIND_AFTER_SECONDS": str(self.remind_after_seconds),
            "PATH": f"{bin_dir}{os.pathsep}{os.environ['PATH']}",
        }
        super().setUp()
        self.session("s1", title="updating icons")
        self.item("s1", "pick-ttl", kind="decision", title="Pick a TTL")

    def fake_notify_send(self):
        """A `notify-send` that writes down each notification as one line, in a directory of its own."""
        bin_dir = Path(tempfile.mkdtemp(prefix="session-board-bin-"))
        self.addCleanup(shutil.rmtree, bin_dir, ignore_errors=True)
        self.notifications = bin_dir / "notifications"
        script = bin_dir / "notify-send"
        script.write_text(f'#!/bin/sh\nprintf "%s|" "$@" >>"{self.notifications}"\necho >>"{self.notifications}"\n')
        script.chmod(script.stat().st_mode | stat.S_IXUSR)
        return bin_dir

    def notified(self):
        return self.notifications.read_text().splitlines() if self.notifications.exists() else []


class InputALiveSessionDoesNotTake(Reminders):
    def test_is_announced_on_the_desktop_once(self):
        self.make_live("s1")

        self.hand_back("s1", "pick-ttl", answer="5m")
        self.assertTrue(self.wait_until(self.notified, timeout=SETTLE_SECONDS))
        time.sleep(SETTLE_SECONDS)

        [notification] = self.notified()
        self.assertIn("updating icons: Claude has not seen your input", notification)
        self.assertIn("Pick a TTL", notification)
        self.assertEqual(len(self.events("reminded")), 1)

    def test_is_not_announced_once_a_watcher_woke_the_session_with_it(self):
        self.make_live("s1")
        self.hand_back("s1", "pick-ttl", answer="5m")

        self.woken_with("s1", "w1")
        time.sleep(SETTLE_SECONDS)

        self.assertEqual(self.notified(), [])

    def test_is_announced_when_the_watcher_that_took_it_vanished_and_no_other_came(self):
        self.make_live("s1")
        self.hand_back("s1", "pick-ttl", answer="5m")

        self.claim("s1", {"watcher": "killed-with-the-reply", "start": True})

        self.assertTrue(self.wait_until(self.notified, timeout=SETTLE_SECONDS))

    def test_is_not_announced_once_the_session_read_it_with_show(self):
        self.make_live("s1")
        self.hand_back("s1", "pick-ttl", answer="5m")

        self.show("s1")
        time.sleep(SETTLE_SECONDS)

        self.assertEqual(self.notified(), [])

    def test_is_not_announced_for_a_session_that_has_ended(self):
        self.make_ended("s1")

        self.hand_back("s1", "pick-ttl", answer="5m")
        time.sleep(SETTLE_SECONDS)

        self.assertEqual(self.notified(), [])

    def test_is_announced_although_another_board_cannot_be_checked(self):
        self.session("odd")
        self.item("odd", "merge-pr-1", kind="action", title="Merge #1")
        self.hand_back("odd", "merge-pr-1", done=True)
        board = json.loads(self.board_file("odd").read_text())
        board["items"]["merge-pr-1"]["user"]["at"] = "not a time"
        self.board_file("odd").write_text(json.dumps(board))
        self.make_live("odd")
        self.make_live("s1")

        self.hand_back("s1", "pick-ttl", answer="5m")
        self.assertTrue(self.wait_until(self.notified, timeout=SETTLE_SECONDS))
        time.sleep(SETTLE_SECONDS)

        self.assertEqual(len(self.notified()), 1)
        self.assertEqual(self.server_log.read_text().count("cannot check the board of session odd"), 1)


class WithRemindersTurnedOff(Reminders):
    remind_after_seconds = 0

    def test_input_a_live_session_does_not_take_is_not_announced(self):
        self.make_live("s1")

        self.hand_back("s1", "pick-ttl", answer="5m")
        time.sleep(SETTLE_SECONDS)

        self.assertEqual(self.notified(), [])


if __name__ == "__main__":
    unittest.main()
