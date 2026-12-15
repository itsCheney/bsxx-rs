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
| Screens open only while a message, a choice or the map is waiting. | no reason recorded | [runtime.md](runtime.md#windows-and-text) |
| The rule that picks the disabled frame of a game menu button (skip, voice). | no reason recorded | `crates/bsxx-runtime/src/session/menu.rs` |
| Which frame a map button shows when the script sets it to 2 (a dim variant in a three-frame strip). | no reason recorded | [runtime.md](runtime.md#map-phase) |

## Screens

| What | Why it is open | Where |
|---|---|---|
| A button click counts on release, over the button the press began on. | no reason recorded | [runtime.md](runtime.md#buttons), `crates/bsxx-runtime/src/screens/button.rs` |
| The per-actor voice and sound settings go back on a config reset. | The engine's reset routine leaves them alone, and what the layout reset buttons reset was not found. | [runtime.md](runtime.md#config), `crates/bsxx-runtime/src/screens/config.rs` |
| The square mode and auto select are kept but not read yet; the sub screen picture is drawn with its own alpha over the screen behind it. | no reason recorded | [runtime.md](runtime.md#config) |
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
| Speaker `n` of the sound side is actor `n + 1`, and a switched-off actor is silent. | The voice start path that applies the per-actor flag was not followed to the mixer. | `crates/bsxx-runtime/src/screens/config.rs` |
| The bit of the voice flag word that the skip check tests is message skipping. | The check was seen but not followed to what sets the bit. | [sound.md](sound.md#not-known-yet) |

## Older builds (2014–20)

| What | Why it is open | Where |
|---|---|---|
| The extra window is probably the window that is not registered in one game's common file. | The game's `bsxx.cfg` was not looked at. | [engine-2014-20.md](builds/engine-2014-20.md#screens-and-cfg) |
| The common state wrapper row of the save table, which names the wrapper. | The common state wrapper was not looked up separately. | [engine-2014-20.md](builds/engine-2014-20.md#saves) |
| A missing key or group is a default, and only the screen part that uses it is disabled. | What each screen does with the default was not checked per screen. | [engine-2014-20.md](builds/engine-2014-20.md#what-the-runtime-needs-for-these-games) |
| The VM reset is called from opcode 0x00 through a core virtual slot. | The core virtual was not followed to it. | [engine-2014-20.md](builds/engine-2014-20.md) (address table) |
| The mutex name is the game id from `bsxx.ini`. | Which string of `bsxx.ini` fills the mutex name was not followed. | [engine-2014-20.md](builds/engine-2014-20.md#start-under-the-probe) |
| The disc check compares the disc image label with the label the launcher looks for. | Doubtful compare; a direct start does not depend on it. | [engine-2014-20.md](builds/engine-2014-20.md#start-under-the-probe) |
| The fallback launcher chain (`boot.exe` as a starter, the attach point after start-up). | Static reading only; none of the chain was run. | [engine-2014-20.md](builds/engine-2014-20.md#start-under-the-probe) |

## Other

| What | Why it is open | Where |
|---|---|---|
| The six switch words of each character entry in the BU data file, read as pose, view, undress level, outfit, underwear and face. | What the words stand for is mostly not known. | `crates/bsxx-format/src/budata.rs` |
| Which lines a set-scene command marks as seen. | no reason recorded | [runtime.md](runtime.md#commands-of-the-2014-to-2020-builds) |
| The movie picture is fitted into the game size with its shape kept, centred on black, without the windows. | Where the engine draws the movie was not followed. | [runtime.md](runtime.md#commands-of-the-2014-to-2020-builds), `crates/bsxx-runtime/src/session/gaps.rs` |
| A movie of unknown length (0) ends at once. | no reason recorded | `crates/bsxx-runtime/src/session/gaps.rs` |
| The BGM is not touched while a movie plays. | The engine's movie class was not followed to the sound. | [runtime.md](runtime.md#commands-of-the-2014-to-2020-builds) |
| The player runs one script frame per 16 ms, so skip and waits run at about 60 frames per second. | The original's rate is set by the display; the display rate was not read. | [runtime.md](runtime.md#skip-and-the-mouse), `crates/bsxx-player/src/main.rs` |
| The read byte of a message is indexed by the message text index of its opcode. | The index the original passes was followed to the byte array, not to where it comes from. | [runtime.md](runtime.md#skip-and-the-mouse) |
| A message stops the voices of the message before it, also when it has none. | The stop in the original's message routine was not followed through. | [runtime.md](runtime.md#skip-and-the-mouse) |
| The voices of a message start with no speaker, so the per-character voice volumes do not apply to them. | How the voice manager picks a character for a message voice was not read. | [runtime.md](runtime.md#skip-and-the-mouse) |
| Left button with the right button held starts skip whatever the settings say. | The original tests a settings byte before it; its meaning was not found. | [runtime.md](runtime.md#skip-and-the-mouse) |
| The game menu skip button shows frame 2 (not the disabled frame) while skip runs and stops it when pressed. | The original's button handler only starts skip; the button state expression was not traced. | [runtime.md](runtime.md#skip-and-the-mouse) |
