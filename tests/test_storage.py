"""How the server keeps the board files: their format version, how it writes them, and that it
is their only writer."""

import json
import subprocess
import unittest

from support import CLI, SERVER, START_SECONDS, BoardTestCase, free_port, pull_url

BOARD_VERSION = 1


class BoardFiles(BoardTestCase):
    def stored_version(self, sid):
        return json.loads(self.board_file(sid).read_text())["version"]

    def test_every_write_stores_the_format_version(self):
        self.session("s1")
        self.assertEqual(self.stored_version("s1"), BOARD_VERSION)

        self.item("s1", "merge-pr-1", kind="action", title="Merge #1")
        self.assertEqual(self.stored_version("s1"), BOARD_VERSION)

        self.hand_back("s1", "merge-pr-1", done=True)
        self.assertEqual(self.stored_version("s1"), BOARD_VERSION)


class ABoardWrittenBeforeBoardFilesHadAVersion(BoardTestCase):
    """A board file without a version, whose board and items were last written before writes
    were numbered."""

    def setUp(self):
        super().setUp()
        board = {
            "session": {"title": "from before", "archived": False, "updatedAt": "2026-12-01T16:00:00Z"},
            "items": {
                "deploy-acme-garden-search-412": {
                    "kind": "deploy",
                    "status": "done",
                    "url": pull_url(),
                    "deployState": "succeeded",
                    "updatedAt": "2026-12-01T15:00:00Z",
                },
                "merge-pr-1": {
                    "kind": "action",
                    "title": "Merge #1",
                    "status": "done",
                    "user": {"done": True, "at": "2026-12-01T14:00:00Z"},
                },
            },
        }
        (self.state / "boards").mkdir(exist_ok=True)
        self.board_file("s1").write_text(json.dumps(board))

    def test_is_read_and_shown(self):
        board = self.api("GET", "board")

        self.assertEqual(board["unreadable"], [])
        self.assertEqual(self.show("s1")["title"], "from before")

    def test_its_deployments_are_found(self):
        status, reply = self.http("GET", "/api/deploy-requests?url=" + pull_url())

        self.assertEqual((status, reply["session"], reply["item"]["deployState"]), (200, "s1", "succeeded"))

    def test_is_left_as_it_is_on_disk_until_its_board_is_written(self):
        before = self.board_file("s1").read_text()

        self.api("GET", "board")
        self.api("GET", "sessions/s1")
        self.assertEqual(self.board_file("s1").read_text(), before)

        self.session("s1", now="resumed")
        stored = json.loads(self.board_file("s1").read_text())
        self.assertEqual(stored["version"], BOARD_VERSION)
        self.assertEqual(stored["session"]["title"], "from before")
        self.assertEqual(set(stored["items"]), {"deploy-acme-garden-search-412", "merge-pr-1"})


class ABoardOfANewerFormat(BoardTestCase):
    def setUp(self):
        super().setUp()
        self.session("s1")
        board = json.loads(self.board_file("s1").read_text())
        self.newer = json.dumps({**board, "version": BOARD_VERSION + 1})
        self.board_file("s1").write_text(self.newer)

    def test_is_named_as_unreadable_with_the_reason(self):
        [unreadable] = self.api("GET", "board")["unreadable"]

        self.assertEqual(unreadable["id"], "s1")
        self.assertIn(f"format version {BOARD_VERSION + 1}", unreadable["error"])

    def test_a_write_of_its_session_is_refused_and_leaves_the_file_as_it_is(self):
        result = self.sb("session", "s1", '{"title": "t"}')

        self.assertEqual(result.returncode, 1)
        self.assertIn("a newer board server wrote it", result.stderr)
        self.assertEqual(self.board_file("s1").read_text(), self.newer)


class AWriteThatACrashInterrupted(BoardTestCase):
    """A server that crashed while it wrote a board, which leaves the temporary file of the write."""

    def setUp(self):
        super().setUp()
        self.session("s1", title="before the crash")
        self.server.terminate()
        self.server.wait()
        self.unfinished = self.state / "boards" / "s1.tmp"
        self.unfinished.write_text('{"session": {"title": "after the cr')
        self.start_server()

    def test_leaves_the_board_as_it_was(self):
        board = self.api("GET", "board")

        self.assertEqual(board["unreadable"], [])
        self.assertEqual(self.show("s1")["title"], "before the crash")

    def test_leaves_nothing_behind_once_the_server_has_started_again(self):
        self.assertFalse(self.unfinished.exists())

    def test_keeps_no_later_write_from_its_board(self):
        self.session("s1", title="after the crash")

        self.assertEqual(self.show("s1")["title"], "after the crash")


class ASecondServerOnTheSameStateDirectory(BoardTestCase):
    """A board server started on another port than the one that runs, with the same state directory."""

    def setUp(self):
        super().setUp()
        self.session("s1")
        self.other_port = {**self.env, "SESSION_BOARD_PORT": str(free_port())}

    def test_refuses_to_start_and_the_first_keeps_working(self):
        second = subprocess.run([SERVER], env=self.other_port, capture_output=True, text=True, timeout=START_SECONDS)

        self.assertEqual(second.returncode, 1)
        self.assertIn(f"another board server uses the state directory {self.state}", second.stderr)
        self.item("s1", "merge-pr-1", kind="action", title="Merge #1")
        self.assertEqual([item["id"] for item in self.show("s1")["items"]], ["merge-pr-1"])

    def test_a_session_command_that_would_start_it_fails_with_the_reason(self):
        result = subprocess.run(
            [CLI, "session", "s1", '{"now": "elsewhere"}'], env=self.other_port, capture_output=True, text=True, timeout=30
        )

        self.assertEqual(result.returncode, 1)
        self.assertIn(f"another board server uses the state directory {self.state}", result.stderr)
        self.assertNotIn("now", self.show("s1"))


if __name__ == "__main__":
    unittest.main()
