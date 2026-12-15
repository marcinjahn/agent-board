#!/usr/bin/env bash
# Regenerates the state files in this directory with the real Python board server, taken from
# the bootstrap commit, so it must run inside a jj workspace of this repository. It leaves the
# boards `rich` and `plain` and the event log `events.jsonl` that the server wrote, and
# `legacy.json`, a board of the unversioned format. The server runs on a free port with a
# temporary state directory and home; nothing outside the temporary directories is touched.
set -euo pipefail

BOOTSTRAP_COMMIT=1c536224a332f317406fdcafb3bbcab0ec340701
fixtures=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)

work=$(mktemp -d)
server_pid=
cleanup() {
  if [[ -n $server_pid ]]; then
    kill "$server_pid" 2>/dev/null || true
  fi
  rm -rf "$work"
}
trap cleanup EXIT

mkdir "$work/bin" "$work/state" "$work/home"
jj file show -r "$BOOTSTRAP_COMMIT" root:bin/board-server >"$work/bin/board-server"

port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')
base=http://127.0.0.1:$port

HOME=$work/home SESSION_BOARD_STATE=$work/state SESSION_BOARD_PORT=$port \
  SESSION_BOARD_REMIND_AFTER_SECONDS=0 \
  python3 "$work/bin/board-server" >"$work/server.out" 2>"$work/server.err" &
server_pid=$!

for _ in $(seq 100); do
  curl -fs "$base/health" >/dev/null 2>&1 && break
  kill -0 "$server_pid" 2>/dev/null || {
    cat "$work/server.err" >&2
    exit 1
  }
  sleep 0.1
done
curl -fs "$base/health" >/dev/null

call() {
  curl -fsS -o /dev/null -X "$1" -H 'Content-Type: application/json' --data-binary "$3" "$base/api/$2"
}

call PATCH sessions/rich '{
  "title": "Zażółć gęślą jaźń 🚀",
  "now": "Zażółć gęślą jaźń 🚀",
  "repo": {"name": "board", "branches": ["main", "dev"], "stats": {"open": 3, "ratio": 0.1}},
  "tags": ["a", ["b", {"c": null}], true],
  "score": 1.5,
  "tiny": 1.5e-07,
  "huge": 1e22
}'

call PATCH sessions/rich/items/ship '{
  "kind": "action",
  "title": "Wdróż zmianę",
  "x-origin": {"tool": "importer", "weights": [0.25, 2.0]},
  "detail": "Kliknij, gdy gotowe",
  "x-rank": 7,
  "status": "open"
}'
call PATCH sessions/rich/items/pick '{
  "kind": "decision",
  "title": "Którą wersję wybrać?",
  "options": [
    {"label": "Stara", "detail": "bez zmian"},
    {"label": "Nowa", "detail": "z poprawkami"}
  ]
}'
call PATCH sessions/rich/items/review '{
  "kind": "pr",
  "title": "Przegląd",
  "url": "https://github.com/example/board/pull/12",
  "linkLabel": "PR 12"
}'
call PATCH sessions/rich/items/review '{"status": "done"}'

call POST sessions/rich/items/ship/user '{"done": true}'
call POST sessions/rich/input '{"watcher": "w1", "start": true}'
call POST sessions/rich/watchers/w1/ended '{"reason": "handed_back", "detail": "Zażółć"}'
call POST sessions/rich/items/pick/user '{"answer": "Nowa — dziękuję ✓"}'
call POST sessions/rich/shown '{}'

call PATCH sessions/plain '{"title": "Plain"}'

# The server may exit before its reply is sent.
call POST shutdown '{}' || true
wait "$server_pid"
server_pid=

cp "$work"/state/boards/rich.json "$work"/state/boards/plain.json "$work/state/events.jsonl" "$fixtures/"

python3 - "$fixtures/legacy.json" <<'PY'
import json
import sys

board = {
    "session": {
        "title": "Zażółć gęślą jaźń 🚀",
        "archived": False,
        "x-meta": {"nested": [1, {"deep": 0.5}], "empty": {}},
        "updatedAt": "2025-01-02T03:04:05Z",
    },
    "items": {
        "task": {
            "kind": "action",
            "x-first": "before",
            "title": "Zrób to",
            "status": "open",
            "x-last": [1, 2.5],
            "user": {"done": True, "at": "2025-01-02T03:04:06Z"},
        },
        "question": {
            "kind": "decision",
            "title": "Która?",
            "options": [{"label": "A"}, {"label": "B", "detail": "d"}],
            "status": "open",
            "user": {"answer": "B", "at": "2025-01-02T03:04:07Z"},
        },
        "numbered": {"kind": "note", "title": "Już z numerem", "status": "done", "seq": 9},
    },
}
with open(sys.argv[1], "w") as file:
    file.write(json.dumps(board, indent=1))
PY
