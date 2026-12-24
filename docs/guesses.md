# Open guesses

This is the only place where guesses are recorded. A guess is a choice made to fit what was read, not something read from the engine program. Everything else in the docs and the code is read from the engine program unless it links here. The authoritative text is where each one lives; this page is an index and should be updated when a guess is settled.

## Layers and drawing

| What | Why it is open | Where |
|---|---|---|
| An animation on a slot of the last commit redraws the whole screen from the slots that commit drew. | The original redraws the live layer list over the rectangle the changed objects marked (Read), which also shows layers not yet committed and cuts the screen effects at the rectangle's edge; whether a script can wait between a layer command and its commit with the layer showing, and how the effects look at the edge, was not tested. | [runtime.md](runtime.md#layer-actions) |
| A made-up bold is `(n - 1) / 50 + 1` pixels wider and `(n - 1) / 50` higher, for a font of n pixels per em. For message text n is that of the four times larger picture. | Windows thickens the glyph itself, outside the engine. The rule is the one FreeType uses to imitate it; whether Windows counts n before or after the fourfold scaling was not checked on a real system. Under Wine the text comes out heavier. | `crates/bsxx-runtime/src/windows/text.rs` |

## Screens

| What | Why it is open | Where |
|---|---|---|
| The square mode and auto select are kept but not read; the sub screen picture is drawn with its own alpha over the screen behind it. | The control handler of the classic config screen for ids 1 and 7 to 9 was not traced to the option word it writes, nor what reads that word. | [runtime.md](runtime.md#config) |
| The sample window of the sound settings shows the chosen background colour under its picture. | The extended config screen's draw (page base, then its controls in list order) has no fill; the classic screen's sample control, which the runtime copies, was not found among the control classes. | `crates/bsxx-runtime/src/screens/config.rs` |
| A log line's speaker name sits on a line of its own above the text, top-aligned. | The placement inside the text object's own draw was not followed. | [runtime.md](runtime.md#backlog), `crates/bsxx-runtime/src/screens/backlog.rs` |
| Scene thumbnails are the composed layers of a line, scaled. | no reason recorded | [runtime.md](runtime.md#museum) |
| bu mode: the voice overlay's close button takes the place of the menu bar and goes back to the screen before, and voices keep playing until the mode is left. | no reason recorded | [runtime.md](runtime.md#museum), `crates/bsxx-runtime/src/screens/bu/mod.rs` |
| bu mode: the typed message window stays in the scene on the other bu mode screens once a name or text was typed; a thumbnail and the image output show it then. | Only the editing screen and an empty window were seen. | [runtime.md](runtime.md#museum), `crates/bsxx-runtime/src/screens/bu/message.rs` |
| bu mode: the rest of a window text line that is too long becomes a line of its own (it is not joined with the next one). | The wrap code was read only as far as the carry to a new line. | [runtime.md](runtime.md#museum), `crates/bsxx-runtime/src/screens/bu/text.rs` |
| bu mode: free messages: the balloon corner radius is 8 without smoothing, the edge is one pixel without shadow, and vertical writing keeps every glyph upright (punctuation is not turned). | The corner radius and the glyph edge were not read; the original draws vertical text with a Windows `@` face. | [runtime.md](runtime.md#museum), `crates/bsxx-runtime/src/screens/bu/message.rs` |
| bu mode: a change of the characters or their switches fades over 1000 ms from the picture before. | The kind of the transition was not read. | [runtime.md](runtime.md#museum), `crates/bsxx-runtime/src/screens/bu/place.rs` |
| bu mode: a switch is off when the body picture of exactly that view, stage, outfit, underwear and pose is missing; an outfit that was not seen is drawn with the off frame. | The original draws an unseen outfit with another blend mode; how that looks was not read. | [runtime.md](runtime.md#museum), `crates/bsxx-runtime/src/screens/bu/place.rs` |
| bu mode: a second right click (or Tab) also brings the hidden buttons back. | Only the return by a left click was read. | [runtime.md](runtime.md#museum), `crates/bsxx-runtime/src/screens/bu/mod.rs` |
| bu mode: a notice that no button brought up (the first one) takes the first button the pointer comes to as its own and stays while the pointer is on it. | Fits the captures of the original; the code path was not followed. | [runtime.md](runtime.md#museum), `crates/bsxx-runtime/src/screens/bu/mod.rs` |

## Plain map phase

| What | Why it is open | Where |
|---|---|---|
| Icons drawn for the lit place always show frame 0. | The original sets an icon's frame in the icon choice only; the draw of the lit place's icons was not found among the map functions read, so whether it sets a frame of its own is not known. | `crates/bsxx-runtime/src/session/plainmap.rs` |
| No fade when a screen of a button closes. | Read: the original runs the same begin, fade included, from the picture the closed screen left on its display buffer. The runtime does not keep the last picture of a closed screen (the screens are not drawn into the session's scene), so it has nothing to fade from. | [runtime.md](runtime.md#plain-map-phase) |
| The picture drawn between the base and the `frame` picture (two picture objects of the map mode are drawn there each time and no `[map phase]` key was found to load them) is empty. | The functions of the map mode that were read (load, hover, draw) do not fill them; a function that does was not found. | `crates/bsxx-runtime/src/session/plainmap.rs` |
| A cfg without `outsource` (the map without `map.dat`, which takes the place states from variables named `plase<N> state`) is not done. | Read: the loader then takes `plase<N> state`, `plase<N> base pos`, `place name pos`, the `ch<N>` pictures with their `mask` keys, `max characters`, `icon<N>/<M> pos` and `result<N>`. How the click and the result work on that path was not read, and no game or `bsxx.cfg` on hand has no `outsource`, so there is nothing to check it against. | [runtime.md](runtime.md#plain-map-phase) |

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
| The volumes, the per character voice map and the settings of items 4 to 14 are applied at load. In the voice map the second float is taken as the background voice volume. | The voice map order (voice, then background voice) follows the entry loader, not a traced setter. The values in the files match `[default volume]`, which supports the scale. The 12 switch bytes after the layer mask of `kk.exe` (黒の教室) were decoded from the program only; no file of it was seen, so the runtime's way of telling that layout from the later one (all bytes 0 or 1) is unchecked. | [saves.md](saves.md), `crates/bsxx-runtime/src/saves.rs` |
| In `kk.exe` the unsaved switch at +0x700 (config screen id 11, drawn between the x countdown and hair lamps) is the ahe switch. | The hair byte (+0xD0E) is tied to bit 5 by the frame it moves in the screen draw (same member as the bit 5 code of `mk4.exe`); the other lamp has no counterpart read. | [saves.md](saves.md) |

## Older builds (2014–20)

| What | Why it is open | Where |
|---|---|---|
| Which of the four windows (message, game menu, information, extra) is not registered in 放課後3's common file (three window bytes). | The cfg does not register windows: `[follow window view]` only lists which window follows which, and every game on hand has just `mesg = game`. The registration is in the engine start-up, which was not followed. | [engine-2014-20.md](builds/engine-2014-20.md#screens-and-cfg) |
| A missing key or group is a default, and only the screen part that uses it is disabled. | What each screen does with the default was not checked per screen. | [engine-2014-20.md](builds/engine-2014-20.md#what-the-runtime-needs-for-these-games) |
| `random bg` takes the names that the whole of `bg signature` matches (a full match, not a search), sorted by code unit. | The draw itself is read (`rand() / 32767 * (count - 1)`, the C library `floor`, then the table index). The engine tests each name of its table with the TR1 matcher, which the called routine tries once at the start of the name (no loop over start positions), so a match must begin at the first character; whether it must also reach the last was not decided. The table is a tree walked in key order and its key comparison was not read, so code unit order is not shown. In the data on hand a name either fits whole or does not fit at all. | [runtime.md](runtime.md#commands-of-the-2014-to-2020-builds), `crates/bsxx-runtime/src/session/gaps.rs` |
| The disc check compares the disc image label with the label the launcher looks for. | Doubtful compare; a direct start does not depend on it. | [engine-2014-20.md](builds/engine-2014-20.md#start-under-the-probe) |
| The fallback launcher chain (`boot.exe` as a starter, the attach point after start-up). | Static reading only; none of the chain was run. | [engine-2014-20.md](builds/engine-2014-20.md#start-under-the-probe) |
| An animated gauge row is drawn over a clean base; the original first draws a picture over the bar's rectangle (mode 0, a plain copy). | Read: the picture is an argument of the animated draw, so the window manager's draw call hands it in; that call (a virtual call) was not found, so what the picture is, and whether a plain copy of it differs from a redraw where the base is translucent, is not known. | `crates/bsxx-runtime/src/windows/gauge.rs` |
| The runtime writes the extra window's gauge rows in a slot only when the game has `desire` rows and the slot's generation is the 2014 kind, with the extra window as window 3 of 4. | The 2014 generation also covers 2018, which has the level form, and a gauge-form game without rows writes nothing where a level-form game writes 8 bytes; the build year is not known to the runtime, and the position of the extra window in the list was not read. | [saves.md](saves.md), `crates/bsxx-runtime/src/saves.rs` |

## Other

| What | Why it is open | Where |
|---|---|---|
| The movie picture is fitted into the game size with its shape kept, centred on black. | The engine presents the video frame to the whole window (`0x490630`, not through the display buffer, so without windows; Read), and the fit is done by `Canvas.dll` (`Render` with the client rectangle) or `StretchDIBits`; whether `Canvas.dll` keeps the shape was not read. | [runtime.md](runtime.md#commands-of-the-2014-to-2020-builds), `crates/bsxx-runtime/src/session/gaps.rs` |
| Pressing the game menu skip button while skip runs stops skip. | Read: the skip handler does nothing when the skip bit is set, and the same left press always reaches the core as the click event, whose running-state branch clears skip first. So the answer depends on whether the button's own press (event sent by the window button object) runs before or after the click event: before, skip stays on and the stop comes from the click; after, skip was just cleared and the handler starts it again. The caller of the button event inside the window code was not found. | [runtime.md](runtime.md#skip-and-the-mouse) |
| A name listed twice in the BGM selector db: the first pair wins. | The exe inserts into an ordered map, which usually keeps the first, but the duplicate case was not traced. | [sound.md](sound.md), `crates/bsxx-runtime/src/session/gaps.rs` |
