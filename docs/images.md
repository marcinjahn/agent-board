# Images

A controllable session can be given images, such as screenshots and photos. Claude Code attaches an
image when the path of an image file is pasted into its prompt, and shows a label such as `[Image #1]`
there. So the page hands the image to the board server, which stores it and answers its path, and then
pastes that path into the session. A session that can take images has an "Add images" button. One that
cannot (a cage that cannot read the images, see below) has none, and pastes, drops and Ctrl+V work
there as before. A session started from the page takes none until it has registered: a paste or a drop
there is answered with "a session that has not registered yet takes no images".

- **At a desk** paste an image, drop image files on the terminal or the message box, or choose them
  with "Add images". **On a phone or tablet** choose them with "Add images". It is the button with a
  picture at the left of the message box.
- **Where an image goes:** pasted or dropped into the terminal, straight into the session's prompt;
  into the message box, it waits there as a pending image. Chosen with the button, it waits at the
  message box when the box has the focus, holds text or already has pending images, and goes straight
  into the prompt otherwise.
- **Pending images** stand in a row above the message box, each a card with a small picture, the
  file's name (whole in its tooltip), its state in words and a `×` to remove it. At most 10
  can wait there. The row takes its height from the terminal; in a phone view too short for that it
  lies over the terminal. The server gets an image only when it is about to be pasted. Pending images
  belong to the session like the text in the message box: they are kept when the page follows the
  session to a new `sid` and when you leave the session's Control view or close it, and dropped with
  the text when you go to another session's Control view or reload the page.
- **The status line** about images stands just above the pending images, or above the message box,
  over the terminal's lower edge; on a small upright screen (under 400 px high and 600 px wide) it
  stands below the terminal instead. It is never higher than what is seen above it: a longer text
  scrolls inside the line.
- **Send** (or Ctrl+Enter) puts the pending images into the prompt one after another, about a second
  apart, then sends the text; with no text it presses Enter. While it runs, the status line says
  "Uploading image 1 of 2…" and then "Waiting for the session…" for each image, "Send", "Add images"
  and the `×` buttons are off and the message box is read-only. "Send" is also off while an image is
  being made ready. Typing in the terminal and the key row are never held back, and with no image
  pending or on its way "Send" works as without images.
- **Types and size:** PNG, JPEG, GIF and WebP up to 5 MiB go as they are. A larger one, or another
  type the browser can read, is made smaller by the page (longest edge at most 2000 pixels) and
  becomes a JPEG, so an animated GIF loses its animation. What the browser cannot read, such as an
  SVG, is refused.

**The page looks for the prompt first.** Before each image it looks for the session's prompt on its
own terminal's screen, once before it hands the image to the board and once before it pastes the path.
Each look lasts up to 10 seconds and goes on as soon as the prompt shows, for example after you close
a menu. A lost connection, a resize or a screen sent anew only makes the page read on, within the same
10 seconds; once an image is in the prompt, the page also writes nothing more unless the prompt still
holds what it held ("The image's label showed, then the prompt changed."). When all images of a
"Send" are in the prompt and a question out of view or a low terminal stops its message, the line says
so and, with no text, to press Enter in the terminal. A look that stops otherwise says one of these,
or, when only some images of a "Send" are in the prompt, "The message was not sent." with how many
are:

- "Looking for the session's prompt…": a look has taken more than a second. Wait, or close what is
  open in the terminal.
- "The board found no prompt at the terminal's cursor that can take an image. Close what is open
  there, or type something if the prompt's last line is empty, then send again. Nothing was sent; your
  message and images are kept." The screen held still and showed no usable prompt.
- "The session's screen kept changing for 10 seconds, so the board could not find its prompt. Send
  again when it is calm. Nothing was sent; your message and images are kept." The screen never held
  still, or the terminal was still drawing or settling its size.
- "The terminal is not connected to the session. Send again when it shows the session. Nothing was
  sent; your message and images are kept."
- "The session is waiting for your answer, out of view. Scroll down in the terminal and answer it,
  then send again. Nothing was sent; your message and images are kept." The session's view is scrolled
  up and a question is open below it.
- "The terminal is too low to show the session's prompt. Close the keyboard or make the terminal
  taller, then send again. Nothing was sent; your message and images are kept." Claude Code shows no
  prompt in a terminal of five rows, which is all a small phone may have left with its keyboard open
  and an image waiting. On a touch screen a "Send" with images therefore closes the keyboard by
  itself and goes on when the prompt shows; you see this line only if the terminal stays too low. A
  touch device whose main pointer is a mouse or trackpad does not count as a touch screen here: the
  keyboard stays open and this line can show. Close the keyboard or make the terminal taller, then
  press "Send" again; your text and images are kept.
- "the session's program takes no paste at the moment": the program has bracketed paste off. The page
  says so at once; send again when the session is back at its prompt.

"Send" after such a stop looks again from the start.

**The page waits for the label.** It pastes the path and waits for Claude Code to show `[Image #N]`.
The page reads only the prompt at the terminal's cursor, so where the label does not show there, the
board cannot confirm an image. A view that is scrolled up does not hide the prompt. Of a draft too
tall for the prompt box, Claude Code shows only the last rows. The page then compares the rows that
show both before and after the paste; if there are none, the image is not confirmed. The next image,
or the message, follows half a second after the label. An image leaves the message box once its
label has shown. The status line says "Uploading image 1 of 2…" while the page uploads an image of a
"Send" ("Uploading image…" for one that goes straight into the prompt), and "Waiting for the
session…" after that, until the label shows.

A resize (the keyboard of a phone or tablet is one), a screen sent anew or a lost connection does not
end a "Send". The page reads on when the screen is steady again, and writes only if the prompt still
holds what it held. It allows:

- 10 seconds in which the screen can be read, for the label;
- 60 seconds for the whole wait from the paste, whether the screen can be read or not;
- 90 seconds for the upload of one image, after which the upload is cancelled ("The image could not be
  uploaded within 90 seconds.").

If the page stops, nothing more is sent, the message stays in the box, the images not taken stay as
pending images, and a line over the terminal's lower edge says why. A refusal by the board stops it
the same way, with the board's reason. If the prompt changes within the half second after a label,
nothing more is sent either ("The image's label showed, then the prompt changed."). The line about a
stop stays until you close it, or until your next paste, drop, choice of files or "Send".

**An image that is not confirmed.** The session may have it all the same. The status line says "Image
not confirmed: look for [Image #N] in the terminal.", or, when some images of a "Send" were taken
already, "The message was not sent." and that the next one is not confirmed. Then it says which of
these happened:

- "The board did not see it within 10 seconds", when the screen showed no label in that time;
- "The session is waiting for your answer, out of view", when at the end of the wait a question is open
  below a view that is scrolled up: scroll down in the terminal to answer it;
- "The terminal is too low to show the session's prompt", when it is so at the end of the wait;
- "The board could not check whether the session took it", when something was typed into the
  terminal during the wait and no label showed, when the screen could not be read long enough within
  the 60 seconds, or when you leave or close the Control view while a label is awaited.

The text and the images are kept, the awaited image with "not confirmed" on its card and the ones
behind it as waiting. Look at the terminal: if `[Image #N]` is there, the image is in the prompt. The
next "Send" sends nothing and warns that the image may already be there. "Send" once more attaches the
image again; "Send the text alone", offered when the box holds text, sends just the text and keeps the
images pending. If the image's path shows in the prompt as text, delete it there.

**For one minute after such a stop, a message may still go out by itself.** A label that shows within
that minute still counts. It finishes the "Send", with its other images and its message, if the box
holds the same text, the same images are pending and nothing was typed into the terminal since;
otherwise the page only says "The session took the image after all. It is in the prompt." When the
minute is over, the page no longer looks, and the status line, if it still says what it said at the
stop of a "Send", says "Image still not confirmed: look for [Image #N] in the terminal. The board
stopped watching for it, so nothing goes out by itself any more. Your message was not sent; it and
your images are kept." (or the same of the next image, after "The message was not sent."). The page
also stops looking when it next writes into the prompt.

**The board types into whichever view is open.** The board types messages, answers and images into
whichever view is open in the session's terminal, and a subagent receives a pasted image as a file
path that it must read itself.

**The list of agents.** An image is also taken while the cursor is in the list of agents below the
prompt. An image sent without text is then put into the prompt but not sent, because Enter would act
on the list: "The images are in the prompt, but the cursor is in the list of agents below it, where
Enter would not send them. Press Escape in the terminal, then Enter."

**A message without an image is sent without a look,** into whatever the terminal shows.

**Ctrl+V** in the terminal of a session that takes images is now the browser's paste. A clipboard with
text pastes its text; one with an image and no text pastes the image. With a clipboard that gives the
browser neither, the key goes to the session as before (at most a quarter of a second later), where
Claude Code reads the clipboard of the session's own machine.

Known limits:

- With a permission question open, Claude Code shows the label where the page does not see it, so the
  page sends nothing on, although the image is in the prompt.
- During the wait, an image attached by another viewer, `[Image #N]` typed, or an earlier prompt
  called back with Up is taken as the page's own.
- Typing in the terminal between the paste and its label can hide the label from the page, which then
  cannot tell whether the image was taken.
- Enter in the terminal sends what is in the prompt, a picture included. Before the label shows,
  the picture may be lost.
- A prompt whose last line is empty takes no image.
- Other colour themes have not been measured. While the list of agents has the focus, a prompt whose
  upper line has scrolled off the screen takes no image.
- While the list of agents has the focus, only the `Message @<name>…` hint counts as an empty prompt;
  with another hint in the prompt, the page may not see the label.
- While the list of agents has the focus, an image is refused if the list holds more than one
  subagent or is cut short.
- The fullscreen renderer was measured on Claude Code 2.1.358 only (columns x rows). At 45x18, 45x30
  and 36x14: an image pasted while Claude was idle, or with the view scrolled up while it ran a
  command, and a question out of view. With the view at the bottom while a command ran: only at 45x18.
  A cut-off draft: at 45x18 and 36x14. While an answer was printed, by a stand-in for the model: at
  several sizes from 36x14 to 60x18, and in low terminals, where the prompt showed from six rows and
  not at five. At other sizes or in another version the page may not know a cut-off draft, a question
  out of view or a terminal that is too low.
- The check reads the terminal's screen and gets no word from the session. When the screen could not
  be read long enough, or something was typed meanwhile, it cannot tell whether the image was taken,
  and sending it again can attach it twice.
- A label that shows very late still finishes a "Send" whose text stands unchanged in the box.
- A page's request that is already on its way can take the size back from a terminal window on the PC
  that has just taken it. A key press in that window takes it again.
- A page's request that had no final answer when the board's connection to its session was replaced
  is asked again, and may win over a viewer used in between.
- When a session's host process hangs, size changes from a page wait until the process goes on, or
  until the session or the page connects again.
- The resize case is held by changing the window's size in a test browser. It was not tried with a real
  tablet's keyboard, a real photo from a tablet, or a large photo in a busy session. Closing the
  keyboard on a "Send" was tried with an imitated keyboard only.
- A path that arrives as plain text is not attached. The model may then read the file without asking
  (auto mode), ask first (manual mode) or be refused (a cage in dont-ask mode).
- Files dropped anywhere but on the terminal or the message box are the browser's, which may open the
  file in place of the board.
- In a phone view only 170 px high with the keyboard closed, the row of pending images also covers the
  bar with the `⋯` menu button. At 120 px or less with the keyboard open, an image cannot be removed
  until the keyboard closes.
- When the page follows the session to a new `sid` in the middle of a Send, its images stay pending,
  although the first may already be in the prompt.

**Where the images are.** The images directory is `images/` in the state directory, with one directory
for each session host. A file is named by the time it was taken (UTC) and a random number, and only
your user can read it. A session host keeps at most 20 images and the whole directory at most 200 MiB,
the oldest going first. An image also goes once it is 24 hours old, or when its session host is gone.
The server applies this with every image it takes, when it starts and once an hour, and removes only
files it named itself; [`cleanup`](updating.md#cleaning-up) removes the whole directory of a session host that is
gone. Claude Code keeps copies of its own of the images it attaches, which the board does not remove.

A cage can read the images only when the state directory is under `~/.claude`, as by default, or under
a cage work root; otherwise a cage session takes no images. No session takes one when the path of the
state directory holds a quote, a backslash or a control character: the board refuses it and says so.
`GET /api/board` names what the board takes in a top-level `images` (`maxBytes` and `types`), and has
`"images": true` on each session that can take an image now.
