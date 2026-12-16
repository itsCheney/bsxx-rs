# Open guesses

This is the only place where guesses are recorded. A guess is a choice made to fit what was read, not something read from the engine program. Everything else in the docs and the code is read from the engine program unless it links here. The authoritative text is where each one lives; this page is an index and should be updated when a guess is settled.

## Layers and drawing

| What | Why it is open | Where |
|---|---|---|
| An animation on a slot of the last commit redraws the whole screen from the slots that commit drew. | The original redraws the live layer list over the rectangle the changed objects marked (Read), which also shows layers not yet committed and cuts the screen effects at the rectangle's edge; whether a script can wait between a layer command and its commit with the layer showing, and how the effects look at the edge, was not tested. | [runtime.md](runtime.md#layer-actions) |

## Screens

| What | Why it is open | Where |
|---|---|---|
| The slot frames of the CG and scene museum pages: the `base` picture holds one frame per slot (parts in slot order), and only the frames of slots that have an entry are drawn. | The owner reports that the original draws no empty slot after the last entry; the draw loop that does this was not read. | [runtime.md](runtime.md#museum), `crates/bsxx-runtime/src/screens/cg.rs` |
| The square mode and auto select are kept but not read; the sub screen picture is drawn with its own alpha over the screen behind it. | The control handler of the classic config screen for ids 1 and 7 to 9 was not traced to the option word it writes, nor what reads that word. | [runtime.md](runtime.md#config) |
| The sample window of the sound settings shows the chosen background colour under its picture. | The extended config screen's draw (page base, then its controls in list order) has no fill; the classic screen's sample control, which the runtime copies, was not found among the control classes. | `crates/bsxx-runtime/src/screens/config.rs` |
| A log line's speaker name sits on a line of its own above the text, top-aligned. | The placement inside the text object's own draw was not followed. | [runtime.md](runtime.md#backlog), `crates/bsxx-runtime/src/screens/backlog.rs` |
| Scene thumbnails are the composed layers of a line, scaled. | no reason recorded | [runtime.md](runtime.md#museum) |
| The background pictures for the scene list come from a game-state list. | Where that list is filled was not found. | `crates/bsxx-runtime/src/screens/bu.rs` |
| The standing picture of each character is its first outfit, pose and face. | no reason recorded | [runtime.md](runtime.md#museum), `crates/bsxx-runtime/src/screens/bu.rs` |
| Shown characters stand side by side along the bottom edge in the character placement. | no reason recorded | [runtime.md](runtime.md#museum), `crates/bsxx-runtime/src/screens/bu.rs` |
| The overlay's close button takes the place of the menu bar, and voices keep playing until the mode is left. | no reason recorded | [runtime.md](runtime.md#museum), `crates/bsxx-runtime/src/screens/bu.rs` |
| The place of the three slot-menu commands inside the menu frame, and the margin at the screen edge. | no reason recorded | [runtime.md](runtime.md#museum), `crates/bsxx-runtime/src/screens/bu_store.rs` |
| Which menu picture frame a chosen menu entry shows (the last of rest, pointer over and chosen). | no reason recorded | `crates/bsxx-runtime/src/screens/bu.rs` |

## Plain map phase

| What | Why it is open | Where |
|---|---|---|
| A map that cannot be set up (no `map.dat`, a picture that is missing, a time of day that `map.dat` does not list) is reported and the script goes on. | The original gives up its begin there and leaves the engine in the map mode with nothing drawn; the way out of that was not followed. | [runtime.md](runtime.md#plain-map-phase), `crates/bsxx-runtime/src/session/plainmap.rs` |
| A character icon picture that is not found, or a picture number of 0, is a blank 1 by 1 icon (a click rectangle of 1 by 1). | The original aborts its begin for a picture that is not found, and leaves a picture number of 0 as an empty picture object whose size was not read. | `crates/bsxx-runtime/src/session/plainmap.rs` |
| Icons drawn for the lit place always show frame 0. | The original sets the frame only in the icon choice and keeps what was last set. | `crates/bsxx-runtime/src/session/plainmap.rs` |
| Only the B key leaves the icon choice; the right button and Escape do not. | The key handler has the B key for this, but the mouse handler of the map mode was not found, so a right click may do it too. | [runtime.md](runtime.md#plain-map-phase) |
| The windows are put away at the begin (the four window states go to off) and not shown again by the end. | The window manager call of the begin takes 0 and was not identified; the next message shows the message window again. | `crates/bsxx-runtime/src/session/plainmap.rs` |
| No fade when a screen of a button closes. | The original runs the same begin and the 500 ms fade again, from the picture the closed screen left, which the runtime does not keep. | [runtime.md](runtime.md#plain-map-phase) |
| The quick save button does only the quick save. | The original calls one more virtual slot of the engine with 1 before it; what that does was not read. | `crates/bsxx-runtime/src/session/plainmap.rs` |
| The picture drawn between the base and the `frame` picture (a picture object of the map mode that no `[map phase]` key was found to load) is empty. | Its loader was not found; it is drawn each time in the original. | `crates/bsxx-runtime/src/session/plainmap.rs` |
| A cfg without `outsource` (the map without `map.dat`, which takes the place states from variables named `plase<N> state`) is not done. | The path exists in the program, but no game on hand uses it. | [runtime.md](runtime.md#plain-map-phase) |
| A slot saved during the phase stores UI mode 1 and does not go back into the phase. | The original stores UI mode 7 and begins the map again at load; `saves.rs` is not touched here. | [runtime.md](runtime.md#plain-map-phase) |

## Skip and the mouse

| What | Why it is open | Where |
|---|---|---|
| A skip held with Ctrl or the mouse chord ignores the `skip unread` switch: it starts on unread text and does not stop at it. | Played in the original, Ctrl skips unread text with the switch off. The Ctrl handler and the message routine, read statically, test the switch and the read byte for both the start and the stop, so the mechanism that lets the held skip through was not found. The runtime follows the played behaviour. | [runtime.md](runtime.md#skip-and-the-mouse), `crates/bsxx-runtime/src/session/skip.rs` |
| Right click and Tab in the config screens go back (layout: close; classic: sub screen to page, page to close). | Taken from play; the handler of the config screens' mouse events was not traced. | [runtime.md](runtime.md#escape), `crates/bsxx-runtime/src/screens/config.rs` |
| The screen mode option is not kept in the saved files, so the game starts windowed. | Where the original keeps it was not traced. | [runtime.md](runtime.md#escape) |
| Wheel down while a message is still being shown only shows the rest of the text; the next notch goes on. | Taken from play. The wheel handler was not traced to the reveal check. | [runtime.md](runtime.md#skip-and-the-mouse), `crates/bsxx-runtime/src/session/skip.rs` |

## Saves

| What | Why it is open | Where |
|---|---|---|
| The volumes, the per character voice map and the settings of items 4 to 14 are applied at load; the movie volume is kept as loaded. The master volume is not stored in `common.dat` (no field found). In the voice map the second float is taken as the background voice volume. | The voice map order (voice, then background voice) follows the entry loader, not a traced setter. The values in the files match `[default volume]`, which supports the scale. The 12 switch bytes after the layer mask of `kk.exe` (黒の教室) were decoded from the program only; no file of it was seen, so the runtime's way of telling that layout from the later one (all bytes 0 or 1) is unchecked. | [saves.md](saves.md), `crates/bsxx-runtime/src/saves.rs` |
| In `kk.exe` the unsaved switch at +0x700 (config screen id 11, drawn between the x countdown and hair lamps) is the ahe switch. | The hair byte (+0xD0E) is tied to bit 5 by the frame it moves in the screen draw (same member as the bit 5 code of `mk4.exe`); the other lamp has no counterpart read. | [saves.md](saves.md) |
| The head words of each character entry in the data store file: the character number, the show flag and a reserved word. | no reason recorded | [saves.md](saves.md#data-store-files), `crates/bsxx-runtime/src/screens/bu.rs` |

## Older builds (2014–20)

| What | Why it is open | Where |
|---|---|---|
| Which of the four windows (message, game menu, information, extra) is not registered in 放課後3's common file (three window bytes). | The cfg does not register windows: `[follow window view]` only lists which window follows which, and every game on hand has just `mesg = game`. The registration is in the engine start-up, which was not followed. | [engine-2014-20.md](builds/engine-2014-20.md#screens-and-cfg) |
| A missing key or group is a default, and only the screen part that uses it is disabled. | What each screen does with the default was not checked per screen. | [engine-2014-20.md](builds/engine-2014-20.md#what-the-runtime-needs-for-these-games) |
| `random bg` takes the names that the whole of `bg signature` matches (a full match, not a search), sorted by code unit, and cuts the draw down (floor). | The engine tests each name of its table with a regex call that was read only as far as its arguments (name range, result, compiled pattern); that the call is a full match, that the table is in plain code unit order and that the helper before the float to int conversion is a floor were not checked. In the data on hand a name either fits whole or does not fit at all. | [runtime.md](runtime.md#commands-of-the-2014-to-2020-builds), `crates/bsxx-runtime/src/session/gaps.rs` |
| The disc check compares the disc image label with the label the launcher looks for. | Doubtful compare; a direct start does not depend on it. | [engine-2014-20.md](builds/engine-2014-20.md#start-under-the-probe) |
| The fallback launcher chain (`boot.exe` as a starter, the attach point after start-up). | Static reading only; none of the chain was run. | [engine-2014-20.md](builds/engine-2014-20.md#start-under-the-probe) |
| The gauge arithmetic of the extra window is plain double precision (a bar of 150 pixels at 50 of 150 is 50 wide). | The code uses x87 instructions; at 53 bit precision, which Windows gives a 32 bit process, that equals double arithmetic. The device of `Canvas.dll` of 放課後3 is made with the FPU-preserve flag; the `Canvas.dll` of 恥辱の制服 is not on disk. At 64 bit a bar could be one pixel narrower for some values. | [runtime.md](runtime.md#windows-and-text), `crates/bsxx-runtime/src/windows/gauge.rs` |
| `play time = 0` ends the gauge animation at once. | The original then takes the length of the file named by `sound` (read from an Ogg header) and its draw divides by the play time; the sound length is not read here and the game has none. | [runtime.md](runtime.md#windows-and-text) |
| The gauge wait ends at the end of the animation whatever the pointer or keys do. | The wait loop also tests two input objects and two lists before it ends the wait (a held button or key, or queued input, may delay it); what they are was not read. | [runtime.md](runtime.md#windows-and-text), `crates/bsxx-runtime/src/session.rs` |
| A gauge row with a negative or not-a-number share, or a `max value` of 0, draws no bar and no digits; a digit frame past the end of the strip is the last frame. | The original keeps the frame its shared digit picture was last set to, and what its blit does with a negative width was not read. | `crates/bsxx-runtime/src/windows/gauge.rs` |
| An animated gauge row is drawn over a clean base; the original first draws a picture over the bar's rectangle (mode 0). | What that picture is was not read. It is probably the window background restored; a full redraw gives the same result. | `crates/bsxx-runtime/src/windows/gauge.rs` |
| Without `base pos` the extra window's rows are placed from the bottom-centre default the base picture uses. | The loader sets the window place from the getter's result for a missing key, which was not read; the game has the key. | `crates/bsxx-runtime/src/windows/gauge.rs` |
| The runtime writes the extra window's gauge rows in a slot only when the game has `desire` rows and the slot's generation is the 2014 kind, with the extra window as window 3 of 4. | The 2014 generation also covers 2018, which has the level form, and a gauge-form game without rows writes nothing where a level-form game writes 8 bytes; the build year is not known to the runtime, and the position of the extra window in the list was not read. | [saves.md](saves.md), `crates/bsxx-runtime/src/saves.rs` |

## Other

| What | Why it is open | Where |
|---|---|---|
| The six switch words of each character entry in the BU data file, read as pose, view, undress level, outfit, underwear and face. | What the words stand for is mostly not known. | `crates/bsxx-format/src/budata.rs` |
| The movie picture is fitted into the game size with its shape kept, centred on black. | The engine presents the video frame to the whole window (`0x490630`, not through the display buffer, so without windows; Read), and the fit is done by `Canvas.dll` (`Render` with the client rectangle) or `StretchDIBits`; whether `Canvas.dll` keeps the shape was not read. | [runtime.md](runtime.md#commands-of-the-2014-to-2020-builds), `crates/bsxx-runtime/src/session/gaps.rs` |
| Pressing the game menu skip button while skip runs stops skip. | Read: the skip handler does nothing when the skip bit is set, and the same left press always reaches the core as the click event, whose running-state branch clears skip first. So the answer depends on whether the button's own press (event sent by the window button object) runs before or after the click event: before, skip stays on and the stop comes from the click; after, skip was just cleared and the handler starts it again. The caller of the button event inside the window code was not found. | [runtime.md](runtime.md#skip-and-the-mouse) |
