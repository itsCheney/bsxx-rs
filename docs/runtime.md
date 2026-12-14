# Runtime

The crate `bsxx-runtime` is the engine side of the VM that needs no window: the layer list, layer actions, commits and transitions, waits, choices, and the screen as an RGBA picture. `bsxx-tool snap` drives it (see [cli.md](cli.md)). The behaviour was read from the engine of 侵蝕 (see [builds/snskdl-2023.md](builds/snskdl-2023.md)); the opcodes themselves are in [vm.md](vm.md).

How sure:

- **Read**: read from the engine program.
- **Guess**: chosen to fit what was read; marked `Guess:` in the code.
- **Unknown**: not read; the runtime reports it once and goes on.

## Clock and frames

The runtime has its own millisecond clock and never looks at the wall clock. Every frame adds a fixed step (1 ms by default), then:

1. steps the transition, the layer actions and the view;
2. ends the current wait if it is over;
3. if nothing is waited for, fetches from the VM and runs one engine opcode (a label mark does not use up the frame).

Two runs of the same script give the same pictures. When the only thing pending is a timer, the clock jumps to its end. The original runs on the wall clock with no fixed step (Read), so frame counts are not comparable.

## Layers

Layers are slots in a list, numbered from the head; a negative number counts from the tail. The head is drawn first, so the first layer is the bottom (Read). Only visible slots are drawn. A deleted slot stays in the list as a free slot and is reused by the next new slot that is not padding; whether the original keeps free slots in the numbering is a Guess.

Loading by kind follows the original:

- kind 1 and 0x81 finish all running actions and empty the list: the picture becomes layer 0;
- kind 2 (and, as a Guess, 0xB, 0xF, 0x10 to 0x12) reuses a slot of the same name and moves it to the tail;
- kind 3 reuses the slot whose name starts with the same four characters, in place;
- kind 0xE puts the picture at the bottom, centred, and creates the missing layers before it (a black picture first, then empty placeholders);
- kind 0 deletes by name; the other kinds get a new slot and are reported.

Names `black`, `white`, `transparent` and `*` plus eight hex digits make a screen-sized solid. The order of the colour digits is a Guess. `reserved` is an empty placeholder. Pictures are looked up by stem (the entry name without folders, cut at the first dot) in the game's graphics archives (`graphics*.bsa`, names compared ignoring case, scanned in name order); when a stem repeats, the last one wins (Read). A `.link` entry holds the stem of its target and becomes an alias of it; chains are followed until nothing more resolves (Read). A name that is not found exactly is tried ignoring ASCII case (Guess).

A picture is a canvas size plus a list of parts, each with its own offset, size and mode. A plain file has one part; a composition has one per frame.

Character pictures (kind 3) are made of parts picked from the name, for example `bu01f0011a11`: the first ten characters name the body, the last two the face, and character 5 is the outfit stage digit. The hair picture is the body stem plus the hair suffix. The face is tried as the name itself, then with pose digit 1, then with outfit 00, then with stage 0 (Read). The engine uses the character's own current outfit stage; that is not modelled, so the name's digit is tried first, then the stages above it up to the last, then the ones below (Guess).

## Drawing

Slots are drawn onto a transparent canvas in list order at layer position plus the picture's own offset. Every part of a picture is drawn in file order, each at the layer position plus its own offset (Read). A loaded part takes its blend mode from the picture header and its opacity from the header too (Read). In the game's files pictures with an alpha plane carry mode 2 and the others mode 0; solid special pictures are drawn in mode 2. With layer alpha 255 the alpha weight is `255 * 255 >> 8`, so a fully opaque pixel is not quite fully opaque (Read). Mode 0 at an opacity below 255 draws as mode 2 (Read). The part's opacity and the layer alpha are multiplied (Guess). Modes 0 to 11 are done: copy, colour key, alpha, additive, grey tint, screen, soft light, linear light, multiply, darken, colour burn and linear dodge (Read). The destination alpha is left alone by modes 3 to 11. Screen and multiply use the integer form of the build's SIMD loops (Read). A mode above 11 draws as alpha and is reported.

Every layer is drawn at its position plus the view offset. Screen-effect slots (0x24) act in place on what is drawn below them in the list, over the screen rectangle moved by the view offset and cut to the screen (Read): reverse flips the colour, grey sets all three channels to (B + 2 (R + 2 G)) / 7, blur is a box filter over all four bytes (horizontal radius, then vertical; a radius under 1 skips that pass, over 127 is cut to 127, the window shrinks at the edge), blackout scales the colour by level / 255 (level 0 or less is black, 255 or more does nothing), afterimage mixes the new picture with the one shown now by `argument / 256` (Read). Effects have no timer; they stay until their slot is hidden or deleted. The afterimage is only computed when the screen is drawn (a commit or a view step); the original draws every frame, so its trail keeps building (Guess).

A character picture is first drawn onto a surface of its own, as large as the body's canvas (the size in the composition header, also when it holds one frame; for a tall picture 2350 x 2990, not the size of the part): body copied, then hair with the colour key (only when hair mode is on, the default; `Config::hair`), then the face parts in their own mode (Read). The surface is then drawn at the layer position like any other picture. Of the face's second part, a vertical strip of eye frames, only the first frame is drawn; the strip is cut into `Config::eye_frames` equal pieces (6 by default) and the top piece is the open one in the data checked. The hair suffix and the number of stages also come from `bsxx.cfg` and are plain config values for now. The eye strip is cut into `eye pattern` (6 in 侵蝕) frames.

Each character slot blinks on the virtual clock (Read): frames 1 to 5 follow each other every 30 ms (`eye anime interval`), then the eyes are open (frame 0) for a wait that two draws of the C library `rand()` give (LCG seed 1, shared by all slots): if the first draw over 32767 is under 0.8 the wait is the second draw times 800 plus 200 ms, otherwise it is the second times 2000 plus 4000 ms. A step happens when more than the interval has passed. The first wait after a picture appears is drawn the same way (a Guess). A plain body keeps its own offset, so the surface is made large enough to hold the face too (a Guess).

## Layer actions

Type 0 moves a layer in a line over `time` x 100 ms (Read; rounding toward zero is a Guess). Types 1 to 3 and 1999 follow the engine's curves (Read), with `time` x 100 ms as the length of a cycle:

- 1 hops: the argument point is the apex; the slot ends at the mirror of its start about the apex's x; `count` hops, a count of 0 or 1 being one.
- 2 swings by the argument amplitude about its start with one sine period per cycle, `count` cycles.
- 3 throws: speed and angle in degrees, gravity 9.8, time scaled by 11.066; it ends when the bottom of the picture reaches the screen bottom, at a point worked out beforehand (the step used for that is a Guess).
- 1999 finishes at once.

Type 7 sets the frame number, which is stored but not drawn. Every end of a wait runs all actions to their end (Read).

Type 6 plays a named keyframe script (`name,number`). The script is a text file (`eyecatch_bg1_sc.txt` in `define.bsa`; scripts name it without the extension, so the archive scan registers stems, as for pictures). `anm*` and `define*` archives are scanned (Read for the roots). The parser follows the engine's: `<layer fps begin end anchor takeover continue surface count layerIncremental>` and `<frame no pos delta_pos opacity scale x_angle y_angle z_angle view layer/>`, an unknown `<layer>` attribute ends the parse, unknown frame attributes are skipped. Playback:

- the frame is `floor(elapsed * fps / 1000)` (fps 29.97 by default); values between keys are linear, before the first and after the last key they hold; integers round down; `layer` is a step track;
- `number` is added to `no`, `begin` and `end` (so it delays the script); a `begin` or `end` the file does not give stays 0;
- `count` passes; past `end` the start moves by the pass length (`ceil(999/fps + 1000/fps * end)` ms);
- position is the anchor point (default centre), opacity is percent, scale draws the picture larger or smaller about its centre (nearest neighbour is a Guess);
- at the end the slot gets the last key's position and opacity; with `continue` false the opacity becomes 0 (Read); when a script has no opacity key the opacity from before is kept;
- if frame 0 is before `begin` and `takeover` is false the slot is hidden (opacity 0) until the first key;
- while skipping, a named action that is the only task is finished at once (Guess for the exact condition).

Not applied: rotation (the units and the quad maths were not read), the `view` rectangle (a crop), and `layer` for pictures that are one strip rather than several parts (a picture with several parts shows only the chosen one).

Opcode 0x3F attaches a script to a layer (Guess: any slot, the engine wants a parts object) and starts it on the clock. Only opacity, `delta_pos` and `layer` are applied (a parts object has no position or scale of its own). It is not a task; nothing waits for it. It plays `count` passes (0 loops for ever) and holds the last frame. `*set<N>`, `*stop[<N>]` and `*resume` are commands on the attached script; what they exactly do is a Guess, in the engine they set a frame, a stop frame and the restart.

An animation that changes a slot of the last commit shows on the screen at once: the screen is drawn again from the layer list for the slots that commit drew, with the same drawing as a commit (position and draw offset, chosen part, scale, part opacity and blend modes, the view offset and the screen effects in list order). That is a Guess; the original's staging was not fully read.

## Commit and transitions

A commit draws the layer list into a new picture and starts a transition from what is shown now. It never blocks; a wait does. Progress is `elapsed / duration * 255`, truncated; above 255 the transition is over (Read). Implemented: cut (0), ordered dither (1), cross-fade (2), hard and soft rule wipes (3, 4), shake with skew, sideways and up and down (5, 6, 7), mosaic in and out (8, 9), three soft comb wipes (0xA, 0xB, 0xC), additive (0xD), subtractive (0xE), spin (0xF), star window (0x10, 0x11), zoom (0x12, 0x13), zoom from a dot (0x14, 0x15), box blur (0x16), dot grid dissolve (0x17), fade from black (0x18), zoomed white overlay through a rule picture (0x19) and flipping tiles (0x1A). All of them are read from the engine; the sine table is built with the float value of pi, so its peaks are 254. The cross-fade uses the original's unsigned wrapping arithmetic. A number above 0x1A ends the transition at once, as the engine does, and is reported.

The original's pictures are bottom-up in memory and the kernels work on rows in that order, so the runtime flips the canvases for kernels 1 and 5 to 0x1A. Row 0 of the dither matrix is the bottom screen row, the comb 0xB runs from the top and 0xC from the bottom, and the dot grids start at the bottom left. That every picture in the engine is bottom-up is a Guess. The shake kernels 5 to 7 write only the pixels they reach, and 0x19 and the alpha bytes of the combs build on what the buffer holds, so a transition owns one output canvas: it starts as the old picture and each step is drawn into it in place (the original does the same on its display buffer; Guess for the start state). Transition 0x19 reads the auxiliary buffer: the rule picture of the last 0x28 commit, or the colour of the last flash; with neither it overlays nothing. A rule picture of another size than the screen is stretched by repeating its edge pixels (a Guess).

## Waits, input, choices

- Message: ends on a click, or by itself in auto mode after `max(floor(len * (speed * f + 1)), voice)` ms (Read). `len` counts UTF-16 units of the text as scripted, `speed` is `[message window] speed` of bsxx.cfg (100 in 侵蝕; `Config::message_speed`) and `f` is 0.5 (`Config::auto_factor`; the original sets it from a user option). The voice length is not known to the runtime yet, so the voice term is 0; skipping drops it, and while skipping a message does not wait.
- Timer (`wait` modes 0 and 1): only time ends it; a click does nothing (Read). Mode 1 also turns skip and auto off.
- Effects (mode 2): ends when no action runs and the view has arrived. A running transition does not hold it (Read).
- Mode 3 and up: waits for a click (a Guess).
- Map: the custom map phase waits for a left click on an icon (see [Map phase](#map-phase)).
- Choices: picking one whose target is a label jumps to it (Read). A choice that stores a value writes it into the variable that the script header lists for register 1000, then the script goes on (Read; see [vm.md](vm.md)); with no such entry the value is dropped and reported. The picks are counted by choice number and stop at 255.

## View, shake and flash

The view offset is added to every layer position (and to the screen-effect rectangle) when the scene is drawn (Read). Modes 1 and 2 set the target to the negative of the arguments (mode 2 moves the old target, so repeated calls add up). The view is stepped once per frame in the original, by the chase: with `r` the share of the duration that has passed, it moves `1 - (1 - r)^4.5` of the distance left, truncated; when both axes move 0 it snaps to the target, and it does so at `r >= 1` (Read). The runtime steps it every `Config::view_step_ms` (16 ms, a Guess for the original's frame time), counted from the call, so the path depends on that step as it does in the original. A short move therefore often lands in one step. Modes 3, 4 and 5 shake sideways, up and down, or both for `time` x 100 ms: each step adds `(256 - u) sin(u) / 16` sideways and `8 cos(u)` vertically to the current offset, with `u = 1024 (1 - s)` and `s` the share of the shake time that has passed (Read); the next step snaps the offset back to the target first, so the shake is a rattle around it. An effects wait does not wait for a shake. The original only shakes (and flashes) when a user option is set; the runtime treats the option as set (Guess).

Flash (0x2B) fills the screen with the colour for 50 ms and shows the scene for 50 ms, `count` times; the original sleeps, so nothing else runs (Read). The session fetches nothing from the VM for `count` x 100 ms and `snapshot` shows the colour in the first half of each 100 ms. A count of 0 or less only fills the auxiliary buffer.

## Windows and text

The window settings are read from `bsxx.cfg` with `bsxx_format::cfg` (`windows/cfg.rs` fills typed structs from it). Windows are not part of the scene. `Session::snapshot()` draws the ones that are on over the scene at the time it is called; `snapshot_scene()` gives the scene alone. Order: message, game, information, extra (a Guess: the order of their numbers), then the select window while a choice is waited for. A game folder without `bsxx.cfg` has no windows, and messages then wait at once as before.

Message window (Read unless marked):

- The base picture sits at `base pos`, or centred on the bottom edge when the key is missing. The text is drawn into a bitmap of the base picture's size at the `text` position; the name into its own bitmap of the `name` size at the `name` position, in white and then tinted with `name color` (multiply, keeping alpha; Guess, as is ignoring the colour's alpha byte). A name colour of 0 means no tint. Order: base, text, name, click glyph.
- The click glyph (unagashi) is drawn only while a message waits for a click, auto mode is off and all text is shown. Its frame goes to the next one every `unagashi speed` ms and wraps. `unagashi info` has four numbers in the data checked (frame width, frame height, frames per row, frames); one number means that many frames stacked at the picture's width.
- Hiding the window (`window_show` off) erases name and text. Showing it again does not bring them back. A message does not show the window by itself.
- The text appears one glyph per frame: a glyph is added once the time since the last one is at least `(int)(speed * factor)` ms, so one glyph per frame at most. `Config::text_speed` is the factor; 0, or skipping, shows all text at once. The factor's default (0.5) is a Guess. A message wait is not offered to the caller (`run_until_blocked`) until all text is shown; a click during the reveal shows the rest and keeps waiting (Guess). In auto mode the deadline counts from the end of the reveal (Guess).

Text layout and glyphs (Read):

- Every character advances by the font's `width`; lines are `height` apart; a line has `line length` cells, and one character of the `prohibited` set may hang after a full line. No other look-ahead. The `prohibited` string is kept as written in the file, so its trailing backslash keeps a full line from breaking just before a `\n` (Guess: the engine may handle the `\n` in the file differently).
- Escapes `\n`, `\b` (scale 1.5), `\s` (0.75), `\m` (1), `\r` (base colour); other escapes are dropped. Tags `<color RRGGBB>` and `</color>`; `<flash>`, `<img>` and unknown tags take no space and are reported once.
- A glyph is a one-bit picture at four times the size, filtered by 4 x 4 blocks to alpha `n * 255 >> 4`. The font height is `size * 96 / 72` pixels. The glyph is placed at the pen plus 2 pixels plus the bearing. With `edge`, a glyph pixel becomes its colour darkened by its alpha with alpha 255 and the eight neighbours take the pixel's alpha by OR; `shadow` ORs the alpha into the pixel that many pixels down and right. The engine's one-bit glyph comes from the system's rasteriser; here a pure-Rust rasteriser (`ab_glyph`) is thresholded at half coverage instead, so shapes differ a little.
- The game names a face of the system (`fontface`) that is not among its files. `Config::font` holds the bytes of a font to use for it; `bsxx-tool snap` looks for a Japanese system font or takes `--font`. `eudcfontface` is a font file in the game folder with the private-use characters; it is used for U+E040 to U+E0FF (moved by 0x5000) and as a fallback for characters the main font lacks.

Select window: the design comes from the first choice's `kind` (-2 is `option2 auto type`, 0 to 9 itself, -101 and below is -100 minus it, anything else 0). Items are stacked around `vertical datum line`, centred, spaced by `interval` plus the hit picture's height; each shows frame 0 of the item picture (which items use frame 1 is not known), then its text at `text pos` with the alignment, tinted with `default color`, then the icon. Nothing is hovered in a headless run. No script of the game that was run through 20000 clicks reached a choice, so this part is only tested with pictures built in code.

Game window: base, then the three lamp icons. The auto lamp shows frame 1 in auto mode; the others stay on frame 0 because the settings they follow are not modelled (Guess). Information and extra windows: base, then the hold icon.

## Events

The runtime does not play sounds or show text. It hands them to the caller as events: sound opcodes with their arguments, messages (name and text), choices, `system`, `system2` and Lua strings that no host handled, scene marks and seen-picture marks, and quit. Anything not done yet is an `Unsupported` event, once per distinct text.

Sound is optional. `Session::set_sound` gives the session a `bsxx_audio::Sound`; the sound opcodes 0x2C to 0x32 then also drive it (0x32 is dropped while skipping, a Guess; 0x3E is only an event), and a script reset stops the one-shot effects and message voices. Every `frame` renders the mixer up to the virtual clock, so it follows idle skips too and no wall clock is read. `capture_audio` and `take_audio` keep the mixed 16-bit stereo samples for a caller that wants a file (`bsxx-tool snap --wav`). Which voice goes with a message is not known, so the caller names it with `play_message_voice`: it plays the voice and makes the auto wait the longer of the text time and the voice length (none while skipping). The sound events are still sent with or without a sound side.

## Saves

`Session::load_slot` and `save_slot` map a slot file ([saves.md](saves.md)) onto the session, and `load_common` and `save_common` do the same for `common.dat`. A file made for another script (different hash) is refused with an error. The VM state (pc, sp, stack, registers, `#` variables, message ring, choices, select operand, label, pending) goes over as it is. The BGM, looping effects and looping voices are string indices of the script and become names for the sound side. Layers are rebuilt in list order from the nodes (see [saves.md](saves.md#how-the-runtime-maps-layers)): kind, name, position, draw offset, frame, alpha, scale, blend mode and visibility are applied, `reserved` padding nodes become empty slots, and the result is shown at once like a commit with id 0. The `@` variables and the choice counters come from `common.dat`. Everything else a file holds is kept in the session as loaded, so load then save gives the same bytes while the live state has not changed. Several mappings are Guesses (ring order, the position fields, the day and time values of the info record); they are marked in `saves.rs`. `bsxx-tool snap --load FILE` runs from a slot.

`Session::after_load(window_states)` is what the engine does after a slot is read: each window takes its saved state (0 is shown; one state per registered window, in the order message, game menu, information), and when the message window is shown, the last message of the ring is drawn again with all of its text at once (Read). The session then waits for a click on it when the VM stands right behind that message (Guess: saves are made at that wait). The extra window is closed (Guess). `save_slot` writes the shown or hidden state of the three windows into the list (0 shown, 1 hidden: a Guess, only 0 is seen in files). The slot loader has to call it at the end of `load_slot` with the states of the file's window list.

## Screens

Engine screens (title, config, save and load, ...) are `screens::Screen` objects on a stack in the session. While the stack is not empty, `frame` only steps the top screen (the clock and the sound go on, the script is not fetched from), `snapshot` draws the scene and then the top screen, and `Session::input(Input)` goes to the top screen. `Session::click` sends Down and Up in the middle of the screen when a screen is open, and `run_until_blocked` returns `Stop::Screen`; `bsxx-tool snap --clicks` uses this for one click per count.

A screen gets a `ScreenCtx` for `frame` and `input`: the clock, the assets, the game's `bsxx.cfg`, the windows (settings and fonts), the optional sound side, the player's `Options`, the rng and the VM (variables and flags). `draw` gets a read-only `DrawCtx`, so pictures a screen needs are loaded in `frame` or `input`. In `input` a screen asks for things with `ctx.close(result)` or `ctx.push(screen)`; `frame` returns a `ScreenStep` (`Continue`, `Push`, `Close`). A close result is `Resume`, `JumpLabel`/`JumpIndex` (close all screens and continue at the label; the label mark is then fetched as usual), `Reset` (as opcode 0x00), `ResetJump` (reset, then go on at a label), `Quit`, or `Open` (replace this screen).

`Options` holds the text speed, the auto factor, the volumes and named flags. It starts from `Config`, and the message reveal and the auto wait read it. Named commands (0x37) ask `screens::open_for` first, then the host. It opens `title`, `config`, `museum`, and with `open save`, `open load` and `open backlog` the save and load screen and the backlog. Options also hold the effect switch bits, the layer action bits, wipe, window mode, skip settings, BGM set, voice mode, window colour, the extra volumes (bgs, bgv, attenuated BGM) and six per-actor voice settings; the volumes are given to the sound side when it is attached and whenever the config screen changes one.

### Buttons

`screens/button.rs` holds what the screens share. A strip picture is cut into equal frames from the top: two for the title buttons (normal, hover), four for `[button object]` and system buttons (normal, hover, fired, disabled). A `_hit` picture is the mask: for the title it is one full-screen 8-bit picture whose value is the button index (255 none); for other buttons any non-zero pixel is a hit, and without a mask the whole rectangle is. Moving onto a button plays the system sound `check` once; a click plays `done`, or `cancel` when the button cannot be used now. Guess: a click counts on release over the button the press began on.

### Title

`system "title"` opens the title screen: the base picture, the hit table, the buttons and the BGM name come from `[title phase]` of `bsxx.cfg`, the picture cross-fades in over 500 ms and the BGM loops. Start and op play `done`, fade the BGM out, reset the VM (the `#` variables and the stack go, the `@` variables stay) and go to the label `prologue` or `opening`. Load opens the save and load screen when the engine has one, else it is reported. Museum pushes the museum over the title. Config pushes the config screen over the title picture. Quit asks a yes/no box (drawn by the runtime) and then quits. `bsxx-tool snap --title N` presses button N.

### Config

The config screen reads `system_config_ex.layout` from `define.bsa` (through `bsxx_format::layout`) and builds the three category pages with their controls, the descriptions shown on hover, and the four common buttons: 124 resets the options, 125 goes back, 126 returns to the title (yes/no box, then reset and label `title`), 127 quits (yes/no box). A slider value is `(x - region x) / (width - 1)`; the text speed and the auto speed keep `1 - value`. The values are written to `Options` at once. Not drawn: the message window preview and the actor voice play buttons. Guess: the first category is shown on open; the default of the effect switches is all on.

### Backlog

`open backlog` (and, in the session, wheel up or PageUp while a message or a choice waits and no screen is open, Read) opens the log. There is no history buffer: the VM keeps the code offsets of the last 50 message opcodes (`Vm::message_ring`), and the screen reads the text, the speaker and the voice names again from the script. The settings are `[log screen]`: `lines` (6) rows of `screen height / lines` pixels (128), the text column at `left pos` (210) with `width` (700) as the wrap width, the `base` picture over the scene (drawn without the windows), the `bar` picture at its place, the `voice icon` left of rows that have a voice and the `voice frame` over a hovered voice row. The text uses the game's message font; the speaker name is tinted with the message window's `name color`. It opens on the newest entries. Wheel up and PageUp show older text, wheel down and PageDown newer; a click on the bar above or below the knob pages; a click on a row with a voice plays it; right click or Tab closes (Read). An empty log shows the line `ログがありません` in the first row. Guess: three entries per notch (the original reads a per-user byte), the name on a line of its own above the text (its place in the original is not known), the knob length and place (`lines / total` of the bar, in proportion to the position; drawn as the bar picture drawn a second time over the knob), top-aligned text, only the first voice of a row plays. Not done: the game menu's `log` button (the game menu buttons are not handled at all yet) and the `\B` name macro in the text.

### Museum

The title's museum button (and `open museum`) opens the museum: `museum_base`, the five mode buttons from `[museum phase]` and the button back to the title (hit ids 0x6b to 0x6f and 0x7d in the original's hit tables, which are plain rectangles; the runtime tests the rectangles). The buttons are four frames: normal, hover, selected, locked (Read). Which modes work is the bit mask in the script's `@museum_state` (read by the name `mode state` gives; BGM 1, bgv 2, CG 4, scene 8, bu 0x10); a button whose bit is clear stays on frame 3 and does not react. The BGM mode is shown first (Read). The page fades in over 500 ms. Right click, Tab and the back button close it, and the title is there again. The `Session` hands the CG seen flags of the loaded common file to the museum when a click may open the gallery.

BGM, bgv, scene and bu show their base picture and are reported as not done.

The CG mode reads `cg.dat` (`bsxx_format::cgdat`: pages of CGs, each with variants that list the pictures drawn on top of each other, then a list of picture names) and the seen flags (`common.dat`, one byte per name, plus the names the script marked with opcode 0x25 in this run). A variant is unlocked when all its names are seen (a name starting with `*` always counts), a CG when one variant is (Read). The page shows `under base` and `base` (the 36 slot frames), the six page tabs (frames normal, hover, current), the percent of unlocked CGs in three digits from the right (Guess: unlocked CGs over all, rounded down), and for each slot with an unlocked CG its thumbnail with a half-black veil unless the pointer is on it. A locked slot draws nothing (Read). A thumbnail is the 128 x 96 picture the game keeps in its `cache` folder (`cg_thumb<page>_<index>`: a plain graphics file, Read); without that file the first unlocked variant is composed and scaled down (Guess). Over each thumbnail go two numbers around a slash, in the order and place the spec gives (the number of unlocked variants on the left, the slot number on the right; what the right number is meant to be is not known). A click on an unlocked thumbnail opens the viewer; a click on a tab changes the page; the wheel does nothing in the gallery.

The viewer composes the variant (names cut at a `:` tag, Guess) over the whole screen with the control strip from `[cg viewer]` at the bottom: previous and next arrows, the exit button, the number of the CG in its page and the CG count of the page (Guess), and the cut-in, hair, steam and voice detail buttons, which are drawn and do nothing (reported). Click on the picture, Enter, Space, wheel down or PageDown go to the next unlocked variant, then the next unlocked CG, over pages and wrapping; wheel up, PageUp and the previous arrow go back (landing on the last variant of the previous CG, Guess). Exit, right click, Tab and Escape return to the gallery.

`bsxx-tool snap --museum N` presses the mode button N (0 to 4) once the museum is open; with `--saves DIR` the `common.dat` there gives the unlock mask and the seen flags. `--wheel N` turns the wheel N notches after the clicks, when the next message waits.

### Save and load screen

`screens::saveload::open(SaveLoadKind::Save | Load, ctx)` makes the engine's data screen; `open save` and `open load` (opcode 0x37) open it too, and `open_with` can grey the save button, as the original does when it is opened from the title. All of its layout comes from `bsxx.cfg`: `[data screen]` (the base pictures, the hit picture, `no begin`, `page max`, `data slots`, the `slotN pos` cells, the page, sort, mode, back, title and exit buttons, the lamp, the `auto only` label and the select frame), `[slot viewer]` (preview panel and overwrite popup), `[main window] thumbnail ratio` and, for the preview text, `[default font]`. A key that is missing reads as nothing.

The screen keeps the scene it was opened over (`Screen::opened`) as its background and as the source of the thumbnail: the box average of the picture in blocks of `1 / ratio` pixels, written bottom-up as BGRA, as the slot files have it. It shows the page of the last used slot (the slot number divided by the cells per page). A cell shows the thumbnail of its slot file; in save mode the auto slot (0) shows the `auto only` label and cannot be used, in load mode only used slots react. The hit picture gives the ids under the pointer: the cells from 0, the page buttons from `no begin`, the sort buttons 0x50 to 0x53, the mode buttons 0x70 and 0x71, back 0x7D, title 0x7E and exit 0x7F. Hovering a cell draws the select frame and the preview (thumbnail, number, date and time in the digit font, the day and time-of-day pictures, the message text in the game's font). A click saves (an empty cell at once, a used cell after the overwrite popup) or loads. Pages turn with the page buttons, the wheel (a positive value is up) and PageUp or PageDown, and wrap. The sort buttons give the number, oldest-first and newest-first orders; empty slots go last in the date orders. The lamp sits on the current sort button. Right click, Tab and Escape go back (or close the popup); the save and load buttons switch the mode on the same background.

The screen cannot reach the session, so it leaves a `SlotRequest` (`Save`, `Load`, `Sort`) in the context, which the session does when the call returns. The files are in `Options::save_dir` (`no000` to `no279`, and `common.dat`, which is written first with the last slot as it was before, as the original does). A save fills in the date and time (UTC, a Guess; `Options::save_time` fixes it for tests), the message text with the speaker in brackets, and the thumbnail; after it the screen stays open and reads the files again. A load closes every screen. The scene caption under the preview is done (see [the scene caption](#scene-caption)). Not done: the `\B` name macro of the text, and the title and exit buttons open the yes/no box first, as the original does: the title button asks `タイトル画面に戻りますか？` and Yes gives `Reset`, the exit button asks `終了しますか？` and Yes gives `Quit`; No stays on the screen. While the box is open it gets the input. The sort mode and the last slot are kept in the session's common file.

`bsxx-tool snap --open load --saves DIR` draws the screen over the scene (with `--load FILE` for a scene), `--mouse X,Y` puts the pointer somewhere and `--click X,Y` clicks, so hover, popup and page states can be drawn.

### Scene caption

A slot saved inside a scene shows `【name】より` under its preview. The info record field +0x4C is the index of the script label that was running when the slot was saved (the session writes the VM's current label there). The label's name is looked up in `scene_name.db` of `define.bsa` ([formats.md](formats.md)); the file name comes from `[main window] scene name db` (`scene_name`; the `.db` is added, a Guess). A label that is not in the file (the day loop labels, `map_main`) gets no caption. The text is drawn right after the day and time block, with the `[slot viewer]` keys `scene name size` (a point size, like the other fonts: 14 gives 19 pixels), `pos`, `align` (0 left, 1 right, 2 centre, about the position), `color` and `edge` (a fill and an outline of 1 pixel, each ARGB). The font is the font of the game's windows. A slot whose +0x48 is not -1 has another caption (the scene chart); it is not drawn because that form is not known. Slot 3 of the real saves shows `【無敵の掌握能力】より` in the place of the original's; the outline and the letter spacing are close but not the same.

## Map phase

`system "custom map"` is the map of 侵蝕 (the plain `map` command, with its own `[map phase]` keys, is not done and stays an unsupported command; 侵蝕 never calls it). The phase has no art of its own: the script lays out the map as ordinary layers, and each icon is a layer of kind 0xA0 (a button object, `image_load_ex name, 160, x, y`; loading the same name again moves the layer). The session in the phase:

1. Sets the UI mode to 9 (`Session::map_active`; slots saved now store it, see [saves.md](saves.md)).
2. Saves slot 0 with the picture the phase will show (a running transition counts as done), unless `[custom map phase] no auto save` is set or there is no `Options::save_dir`. This is the same path as a save from the data screen.
3. Finds the variable named by `[custom map phase] result` (`#select_value`); with no such variable the phase ends at once and the script goes on, with a note. Skip and auto are stored and turned off, unless `no store flag` is set. `select object` and `result table` are not read (a note says so); `type` is not read by the original either.
4. Waits (`Wait::Map`, `Stop::Map`): the script does not run, the clock and the layers do.

A button object is a strip picture cut into two frames, top and bottom (normal and hover). Its select value is the number `[button object]` gives for the picture name; a name that the section does not list (while the section has entries) fails the layer, and a value with `#` (a definition file) or two numbers is reported and not done. The hit mask is `<name>_hit`, an 8-bit picture where a palette index other than 0 is a hit, tested at the pointer minus the layer position. Without a mask the opaque pixels of the first frame count (a Guess). Each frame the session tests every visible button: a hit button shows frame 1 and a miss frame 0; the `check` sound plays when the pointer enters a button; the topmost hit button (the last in the list) writes its value into the result variable. The value stays when the pointer leaves. While an engine screen is open nothing is tested.

`Session::input` outside a screen feeds the phase: `Move` sets the pointer; a left `Down` on a button ends the phase. Ending restores skip and auto, resumes the VM after the `system` call, plays no sound and makes no transition; the script then dispatches on the variable. A press away from the icons does nothing. The right button (which hides the windows in the original), the game menu and the info window are not handled by the phase.

A slot with UI mode 9 loads into the phase again: after the layers are back the phase begins as above, but no auto save is made, and the restored buttons are tested at once. The buttons come back with the layers (the frames and masks are made when the picture is set); the only button state a slot keeps is the frame.

`bsxx-tool snap --until map` runs the game, clicking through messages and taking the first choice, until the phase waits; `--mouse` and `--click` are then applied. For 侵蝕 `--title 1 --until map --ms 2000` shows the first map (the entry transition takes a second), `--mouse 650,400` hovers an icon and `--click 650,400` picks it (the script then runs the event of that icon; `--ms` or `--clicks` go on from there). `--load FILE` of the auto save goes straight back into the phase.

## Not done

- Windows: the face picture of the message window (where the face name comes from is not known), the multi-message slots, the cut-in and counter overlays, window opacity, the hover state and item frame of the select window, the date and number displays of the information window, and sliding in `show area`.
- Text: the bold weight of the font, the vertical writing of a face starting with `@`, and the private-use characters U+E000 to U+E004 (their table is not read).
- Keyframe scripts: rotation, the `view` crop, strip pictures for the `layer` track; the auto start of a parts object's script when its picture loads.
- View mode 0 (look at an anchor): the anchor numbers and the database file are not read, so it is reported.
- Composite picture names starting with `|`; frame numbers of a picture; blend modes above 11 (a mask blit). The `is animeted` system command is not answered, so scripts that wait on it with a host-less runner take their no-animation branch.
- Character pictures: the engine's own outfit stage, the position database offsets, tall pictures' view shift, and the extra face variants.
- Loose picture folders and archives other than the graphics archives are not searched.
- Named `system` commands other than `title`, `config`, `custom map`, `museum`, `open save`, `open load` and `open backlog` (the plain `map` among them; a caller can supply a host); the museum's BGM, bgv, scene and bu modes; picking the voice of a message by itself.
- Saves: the read flags, the scene flags, volumes and most other `common.dat` fields (kept as loaded, not used); the colour adjustment of the object manager (kept for writing back, not applied to the pictures); screen-effect layers are not written. Lua. Sound: the BGM selector, the 0x3E preload, voice-end handling on a click.
