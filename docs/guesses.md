# Open guesses

This is the only place where guesses are recorded. A guess is a choice made to fit what was read, not something read from the engine program. Everything else in the docs and the code is read from the engine program unless it links here. The authoritative text is where each one lives; this page is an index and should be updated when a guess is settled.

## Layers and drawing

| What | Why it is open | Where |
|---|---|---|
| How a layer fade reaches a multi-part picture, and whether an action alpha replaces the header opacity. | The blitter ignores the opacity byte of an object that has parts, and no code that copies it to the parts was found. | [runtime.md](runtime.md#drawing), `crates/bsxx-runtime/src/compose.rs` |
| The afterimage effect is computed only when the screen is drawn, not on every frame. | no reason recorded | [runtime.md](runtime.md#drawing) |
| The surface for a character's face is sized to hold the face, clipped to the body canvas. | The two agree only when every piece lies inside the body canvas and the body has no offset; a face offset against a body with an offset was not settled. | [runtime.md](runtime.md#drawing), `crates/bsxx-runtime/src/bustup.rs` |
| Turned pictures: the rounding of the texture lookup and the origin of the buffer rows. | no reason recorded | [runtime.md](runtime.md#layer-actions) |
| An animation on a slot of the last commit redraws the whole set of slots that commit drew. | What raises the redraw for an animation and which rectangle it gets was not followed. | [runtime.md](runtime.md#layer-actions) |
| The view step of 16 ms stands in for the original's frame time. | The original's main loop only sleeps 1 ms between frames, so its rate is set by the display. | [runtime.md](runtime.md#view-shake-and-flash) |

## Windows and menu

| What | Why it is open | Where |
|---|---|---|
| The select window is drawn last, while a choice is waited for, and its place is a guess. | no reason recorded | [runtime.md](runtime.md#windows-and-text), `crates/bsxx-runtime/src/windows/mod.rs` |
| The hero name words `\A` and `\B` stay fixed while a game runs. | Nothing that changes them was found (no writer was found). | [runtime.md](runtime.md#windows-and-text) |
| The font used for characters the main font lacks is the game's eudc font. | no reason recorded | [runtime.md](runtime.md#windows-and-text) |
| The game window's lamp icons are drawn over its system buttons. | The window draws its base and lamps itself; the buttons are separate objects, and their order against the lamps was not found. | [runtime.md](runtime.md#windows-and-text), `crates/bsxx-runtime/src/windows/mod.rs` |
| The disabled frame of the game menu buttons other than skip, auto and voice (save, load, quick save, config, log, status, dress). | The button state classes were found (skip, auto and voice, hold, fire, view, disabled in replay; one class test is bit 3 of the engine state word, another the replay byte), but which class each of the other ids uses, and the condition of the plain system button, were not matched. The runtime shows the disabled frame when a click would do nothing. | `crates/bsxx-runtime/src/session/menu.rs` |
| Which frame a map button shows when the script sets it to 2 (a dim variant in a three-frame strip). | no reason recorded | [runtime.md](runtime.md#map-phase) |

## Screens

| What | Why it is open | Where |
|---|---|---|
| The square mode and auto select are kept but not read; the sub screen picture is drawn with its own alpha over the screen behind it. | The control handler of the classic config screen for ids 1 and 7 to 9 was not traced to the option word it writes, nor what reads that word. | [runtime.md](runtime.md#config) |
| The sample window of the sound settings shows the chosen background colour under its picture. | The control's draw was not traced to a fill. | `crates/bsxx-runtime/src/screens/config.rs` |
| A log line's speaker name sits on a line of its own above the text, top-aligned. | The placement inside the text object's own draw was not followed. | [runtime.md](runtime.md#backlog), `crates/bsxx-runtime/src/screens/backlog.rs` |
| Scene thumbnails are the composed layers of a line, scaled. | no reason recorded | [runtime.md](runtime.md#museum) |
| The background pictures for the scene list come from a game-state list. | Where that list is filled was not found. | `crates/bsxx-runtime/src/screens/bu.rs` |
| The standing picture of each character is its first outfit, pose and face. | no reason recorded | [runtime.md](runtime.md#museum), `crates/bsxx-runtime/src/screens/bu.rs` |
| Shown characters stand side by side along the bottom edge in the character placement. | no reason recorded | [runtime.md](runtime.md#museum), `crates/bsxx-runtime/src/screens/bu.rs` |
| The overlay's close button takes the place of the menu bar, and voices keep playing until the mode is left. | no reason recorded | [runtime.md](runtime.md#museum), `crates/bsxx-runtime/src/screens/bu.rs` |
| The place of the three slot-menu commands inside the menu frame, and the margin at the screen edge. | no reason recorded | [runtime.md](runtime.md#museum), `crates/bsxx-runtime/src/screens/bu_store.rs` |
| Which menu picture frame a chosen menu entry shows (the last of rest, pointer over and chosen). | no reason recorded | `crates/bsxx-runtime/src/screens/bu.rs` |
| The dress preview pose is 1 when no picture of the character is on screen. | The original reads a script variable per character, which the cfg does not name. | [runtime.md](runtime.md#dress-screen) |
| The wheel step on the free-sight view meter. | no reason recorded | [runtime.md](runtime.md#free-sight-screen) |
| Status screen conditions: operator precedence follows C, and unary `!` and `-` are accepted. | The precedence is fixed by the tokenizer that builds the list, which was not followed. | [runtime.md](runtime.md#status-screen), `crates/bsxx-runtime/src/screens/status.rs` |

## Saves

| What | Why it is open | Where |
|---|---|---|
| The head words of each character entry in the data store file: the character number, the show flag and a reserved word. | no reason recorded | [saves.md](saves.md#data-store-files), `crates/bsxx-runtime/src/screens/bu.rs` |

## Sound

| What | Why it is open | Where |
|---|---|---|

## Older builds (2014–20)

| What | Why it is open | Where |
|---|---|---|
| Which of the four windows (message, game menu, information, extra) is not registered in 放課後3's common file (three window bytes). | The cfg does not register windows: `[follow window view]` only lists which window follows which, and every game on hand has just `mesg = game`. The registration is in the engine start-up, which was not followed. | [engine-2014-20.md](builds/engine-2014-20.md#screens-and-cfg) |
| The common state wrapper row of the save table (same size as 侵蝕's in all five programs). | The wrapper's functions were not looked up in each program; only the slot system state writer and reader were compared. | [engine-2014-20.md](builds/engine-2014-20.md#saves) |
| A missing key or group is a default, and only the screen part that uses it is disabled. | What each screen does with the default was not checked per screen. | [engine-2014-20.md](builds/engine-2014-20.md#what-the-runtime-needs-for-these-games) |
| The disc check compares the disc image label with the label the launcher looks for. | Doubtful compare; a direct start does not depend on it. | [engine-2014-20.md](builds/engine-2014-20.md#start-under-the-probe) |
| The fallback launcher chain (`boot.exe` as a starter, the attach point after start-up). | Static reading only; none of the chain was run. | [engine-2014-20.md](builds/engine-2014-20.md#start-under-the-probe) |

## Other

| What | Why it is open | Where |
|---|---|---|
| The six switch words of each character entry in the BU data file, read as pose, view, undress level, outfit, underwear and face. | What the words stand for is mostly not known. | `crates/bsxx-format/src/budata.rs` |
| Which lines a set-scene command marks as seen. | The handler only parses the text, clamps the number against the scene list and stores it as the current scene; the marking is in a callee that was not followed. | [runtime.md](runtime.md#commands-of-the-2014-to-2020-builds) |
| The movie picture is fitted into the game size with its shape kept, centred on black, without the windows. | Where the engine draws the movie was not followed. | [runtime.md](runtime.md#commands-of-the-2014-to-2020-builds), `crates/bsxx-runtime/src/session/gaps.rs` |
| A movie of unknown length (0) ends at once. | no reason recorded | `crates/bsxx-runtime/src/session/gaps.rs` |
| The BGM is not touched while a movie plays. | The engine's movie class was not followed to the sound. | [runtime.md](runtime.md#commands-of-the-2014-to-2020-builds) |
| The player runs one script frame per 16 ms, so skip and waits run at about 60 frames per second. | The original's rate is set by the display; the display rate was not read. | [runtime.md](runtime.md#skip-and-the-mouse), `crates/bsxx-player/src/main.rs` |
| Pressing the game menu skip button while skip runs stops skip. | The original's handler does nothing when the skip bit is set (it needs the other state bits clear); whether the same press also reaches the click event that stops skip depends on which gets the press first, which was not followed. | [runtime.md](runtime.md#skip-and-the-mouse) |
