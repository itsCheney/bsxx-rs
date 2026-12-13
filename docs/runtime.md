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

- kind 1 and 0x81 finish all running actions, then take a new slot;
- kind 2 (and, as a Guess, 0xB, 0xF, 0x10 to 0x12) reuses a slot of the same name and moves it to the tail;
- kind 3 reuses the slot whose name starts with the same four characters, in place;
- kind 0xE puts the picture at the bottom, centred, and creates the missing layers before it (a black picture first, then empty placeholders);
- kind 0 deletes by name; the other kinds get a new slot and are reported.

Names `black`, `white`, `transparent` and `*` plus eight hex digits make a screen-sized solid. The order of the colour digits is a Guess. `reserved` is an empty placeholder. Pictures are looked up by file name without extension, ignoring case, in the game's `.bsa` archives; the first frame is used.

## Drawing

Slots are drawn onto a transparent canvas in list order at layer position plus the picture's own offset. The default mode of a loaded picture is alpha (a Guess). With layer alpha 255 the weight is `255 * 255 >> 8`, so a fully opaque pixel is not quite fully opaque (Read). The copy and colour-key modes exist; other modes draw like alpha and are reported. Screen-effect slots (0x24) take a place in the list but draw nothing.

## Layer actions

Type 0 moves a layer in a line over `time` x 100 ms (Read; rounding toward zero is a Guess). Types 1, 2, 3 and 1999 run for their time and only apply an end position (a Guess); they are reported. Type 6 (named keyframe actions) is not done. Type 7 sets the frame number, which is stored but not drawn. Every end of a wait runs all actions to their end (Read).

## Commit and transitions

A commit draws the layer list into a new picture and starts a transition from what is shown now. It never blocks; a wait does. Progress is `elapsed / duration * 255`, truncated; above 255 the transition is over (Read). Implemented: cut (0), ordered dither (1; the matrix axis order is a Guess), cross-fade (2), hard and soft rule wipes (3, 4), additive (0xD) and subtractive (0xE). The cross-fade uses the original's unsigned wrapping arithmetic. Other numbers draw as a cross-fade and are reported. A rule picture of another size than the screen is stretched by repeating its edge pixels (a Guess).

## Waits, input, choices

- Message: ends on a click, or by itself in auto mode after a fixed time (a Guess; the original works it out from the text and voice). While skipping, a message does not wait.
- Timer (`wait` modes 0 and 1): only time ends it; a click does nothing (Read). Mode 1 also turns skip and auto off.
- Effects (mode 2): ends when no action runs and the view has arrived. A running transition does not hold it (Read).
- Mode 3 and up: waits for a click (a Guess).
- Choices: picking one whose target is a label jumps to it (Read). A choice that stores a value into a variable is reported and the script goes on; which variable is not known. The picks are counted by choice number.

The view (`view` modes 1 and 2) moves the whole picture; the sign and the straight-line movement are Guesses (the original eases the movement).

## Events

The runtime does not play sounds or show text. It hands them to the caller as events: sound opcodes with their arguments, messages (name and text), choices, `system`, `system2` and Lua strings that no host handled, scene marks and seen-picture marks, and quit. Anything not done yet is an `Unsupported` event, once per distinct text.

## Not done

- Windows and text drawing. `window_show` only keeps its state; the window layout comes from `bsxx.cfg`, which is not read yet, so the screen size is an option.
- Named layer actions and the curves of action types 1, 2, 3 and 1999.
- Screen effects (0x24), flash (0x2B), view anchors and view modes 3 to 5, `attach` (0x3F).
- Composite picture names starting with `|`, multi-frame pictures.
- Transitions other than the ones listed above.
- Choices that store a value; named `system` commands (a caller can supply a host).
- Saves, Lua, sound.
