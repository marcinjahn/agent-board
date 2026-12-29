# Internals

How the parts of the board work inside, for whoever changes the code.

## Pause and silence

A session's `pause` and `silenced` are members of the session in its board file, written only where
there is one; a session without them is answered as before. The rules are in
`board-core/src/pause.rs` and `board-core/src/paused_and_silenced.rs`:

- The gentle, the forced and the resume message are constants. A route takes only whether to force.
  A forced pause sends another text than a gentle one, and no key. It counts as paused when its turn
  has ended, also while background tasks still run; a gentle one waits for those too.
- A pause ends with the confirmed resume message, a prompt of the user's own, "End session", or
  Resume when no pause message was ever typed. The end of the program, a restart of the server, a
  board answer and `/clear` leave it. When a session's id changes, both records move to the new
  board.
- A pause or resume message is held while a question is open in the terminal, and dropped when the
  pause or the program ends.
- `paused_and_silenced.rs` says what a pause or a silence changes for a reader: the group, the words,
  whether the count is in a total, whether a notice is due. It works out no ordinary group or count.
  Its cases are `web/tests/fixtures/paused-and-silenced.json`, the one table for the host's rule and
  the page's.
- A silenced session gets no notice, and cleanup keeps a session with a pause.
