# Engine of 侵蝕 (2023)

`snskdl.exe`, SHA-256 `3aafb764b0ec05703c016f36a80e57eed9a4b7da1c94d632cee7f838f9881ca2`, PE time stamp 2023-08-15 02:02:50 UTC, 32-bit, image base 0x400000. Script `BSXScript 3.3`. The VM description in [../vm.md](../vm.md) was read from this build.

| What | Address |
| --- | --- |
| Script loader | 0x449B00 |
| VM fetch loop | 0x44A120 |
| VM reset (opcode 0x00) | 0x44A010 |
| Call, return | 0x44BDC0, 0x44B2C0 |
| Engine step (runs one engine opcode) | 0x40E580 |
| Frame update | 0x40B330 |
| Choice resolve | 0x44B380 |
| Named commands (0x37) | 0x40FA70 |
| Message (0x1D) | 0x410FB0 |
| Image layer manager vtable | 0x57AD3C |
| Frame update: wait and state machine, transition step | 0x40B330 |
| Transition start (id, duration) | 0x4108F0 |
| Transition step | 0x410950 |
| Transition finish | 0x410A80 |
| Message shown, decides skip, auto or click wait | 0x411A80 |
| Movie: start (`op`, `staffroll`; not while skip is on), per-frame update, stop (called first by the key and left click handlers) | 0x461240, 0x4611F0, 0x4613C0 |
| Movie class: constructor, open (DirectShow graph with a texture renderer), is-playing test, set graph volume | 0x461360, 0x429140, 0x429530, 0x429710 |
| Main loop (frame update, then `Sleep(1)`; once a second the frame counter goes into the window title), timer period set to 1 ms, bitmap copy to the window | 0x446CA0; 0x48F690; 0x490630 |
| End of a wait (runs layer actions to their end) | 0x411B90 |
| Clear skip, clear auto | 0x411CC0, 0x411DB0 |
| `auto save` command (core virtual 0x134: does nothing while flag bit 3 is set; the museum's scene replay sets and clears that bit) | 0x428500, 0x411F70, 0x4C5510 |
| Engine flag word getter (bit 1 skip, bit 2 auto; 0x32 tests bit 1), skip set (key handler, skip toggle), auto set | 0x4048C0; 0x40BB60, 0x40CB70; 0x40CC70 |
| Transition dispatcher (output is picture 0 of the layer manager, old picture 2, new picture 1, rule picture 3) | 0x461530 |
| Commit (0x27: skip makes the id 0, windows drawn on the new picture, display copied to the old picture, transition start) | 0x40E580, 0x40A960 |
| Picture buffer creator (positive height), picture from file header | 0x491DD0, 0x492140 |
| Transition kernels | 0x439480 to 0x43B5D0 |
| Effect object constructor (sine table), box blur 0x16, dot grid 0x17 | 0x4394A0, 0x439AA0, 0x439E50 |
| Kernels 5 to 7, 8 and 9, 0xA to 0xC, 0xF | 0x43A430 to 0x43A5C0, 0x43A960, 0x43AB10 to 0x43AE80, 0x43A660 |
| Kernels 0x10 and 0x11 (star), 0x12 to 0x15 (zoom), 0x18, 0x19, 0x1A | 0x43A0B0 and 0x43A250, 0x43A780 and 0x43A870, 0x4399B0, 0x43B200, 0x43B5D0 |
| Ordered dither (id 1) | 0x43B020 |
| Picture blitter and its mode table, mode helpers 3 to 11 | 0x494330, 0x494DA8, 0x490FD0 to 0x4919F0 |
| Picture header read (blend mode at header byte 0x3F, opacity from 0x3E) | 0x492640, 0x5498C0 |
| Screen effects: compose walk, effect dispatcher | 0x497990, 0x4935C0 |
| Screen effect bodies: reverse, grey, blur, blackout, afterimage | 0x4938C0, 0x493900, 0x493990 and 0x493C50, 0x493F50, 0x494100 |
| Flash (0x2B) | 0x4614B0 |
| Layer manager singleton accessor | 0x4618E0 |
| Layer load by kind, per-kind handlers | 0x42A270, 0x42CA00 to 0x42D400 |
| Layer: image change (0x39), replace (0x21), show (0x22) | 0x42AE10, 0x42AC60, 0x42BBF0 |
| Layer: timed action, named action, stop actions | 0x42BDE0, 0x42C000, 0x42C230 |
| Layer swap | 0x497EE0 |
| Slot by number, slot by name, take a free slot, move to tail | 0x4980B0, 0x498130, 0x497B90, 0x498040 |
| Screen effect slot (0x24) | 0x454950 |
| Task start, task update | 0x455F40, 0x4560A0 |
| Keyframe script: load and parse, `<layer>`, `<frame>`, tokenizer | 0x456B30, 0x458A30, 0x458510, 0x458430 |
| Keyframe script: task init, sample, apply | 0x455FA0, 0x456D30, 0x456880 |
| Keyframe script: frame from time, loop length | 0x455F10, 0x455EE0 |
| Turned picture: quad builder (scale, x, y, z turns, projection), axis turns, projection, signed area, bounds | 0x495780, 0x4953B0, 0x4954A0, 0x495590, 0x495680, 0x495B00, 0x495BE0 |
| Turned picture: draw branch and scanline fill | 0x494330, 0x494DE0 |
| Script resource table, script archive scan (`anm`, `define`) | 0x47E6A0, 0x469E70 |
| Attach (0x3F), parts object attach and commands, per-frame update | 0x42BD60, 0x501380, 0x5014C0, 0x500E40 |
| Choice value register lookup (header entries) | 0x44B830 |
| Message text time (auto wait) | 0x5066D0 |
| Character picture update (eye blink), constructor of the object (blink wait and last step start at 0) | 0x4FA010, 0x4298A0 |
| View object, per-frame view update | 0x45BFE0, 0x45BC80 |
| View: move start (mode 1, 2 inline in the engine step), shake start (modes 3 to 5, zeroes the type while the wipe switch is off) | 0x45BBA0, 0x45BC40 |
| Wipe switch test (all effect bit 31 of the option word at +0x854, wipe at +0x83C of the system object; also gates flash, shake and the transition step) | 0x4614B0, 0x45BC40, 0x410950 (switch toggle 0x4D57C0) |
| Picture loader by name (solid colours, placeholder, composite; `*` colour digits at 0x444E87) | 0x444C40 |
| Resource name table: find (exact wide string compare, no case folding), name compare | 0x47E5A0, 0x425C80 |
| Picture decoder | 0x5498C0 |
| Probe point: fetch has returned, opcode in `eax`, VM in `ebx` | 0x40E5F2 |
| Blitter reads each part's own opacity byte (a picture with parts recurses over its parts); part choice sets the bytes to 0 and 0xFF | 0x494330, 0x496790 |
| Per-frame object draw pass (the afterimage slot marks the screen dirty), scene compose over the dirty rectangle | 0x4978E0, 0x44F230 |
| Redraw of the live list into the display (core virtual 0xF4), then window pictures, window contents and the select window | 0x410640, 0x40B330 |
| Window manager vtable; draw of window pictures (window virtual 0xC), draw of window contents (window virtual 0x70) | 0x57F9D4; 0x5085A0, 0x508AB0 |
| Game window: base and lamps; buttons | 0x5046D0; 0x41AA30 |
| Game window lamp frames, set in the window's own draw just before it draws base, auto, cut-in, hold and sp strip lamps in that order: auto = the auto-mode byte (state +0x858), cut-in = bit 3 of the effect flags when their top bit is set (state +0x854), hold = the window's hold byte, sp strip = a variable equal to a reference | 0x5046D0 |
| Game window setup: loads the lamp pictures from `autoex icon`, `cut-in icon`, `hold icon`, `sp strip icon` (each strip 2 frames, frame = height / 2, starting at 0) | 0x5043C0 |
| Turned picture: texture lookup (constant 0.4 at 0x57FAA8), rows from the smallest y | 0x494DE0, 0x495BE0 |
| Glyph pick (private-use codes, main font otherwise) | 0x4989A0 |
| Button object per-frame state and frame lists | 0x4FB480 |
| Movie renderer class vtable, frame to the window, present of a DIB to the client rectangle | 0x57B284, 0x460DB0, 0x490630 |

Save files, see [../saves.md](../saves.md):

| What | Address |
| --- | --- |
| System parameter object: getter, constructor (global 0x5A30F8) | 0x44CFC0, 0x44D030 |
| Path format strings (`%ssave\common.dat`, `%ssave\no%03d`) | 0x57A3DC, 0x57A400 |
| Start-up (registry, mutex, ini), registry `DataPath`, set data folder, create `save\` | 0x446EF0, 0x47E520, 0x44D5C0, 0x4164C0 |
| MD5 of the code section, caller that stores it | 0x47E110, 0x44EFB0 |
| Save common, load common (core virtuals 25, 26) | 0x4142C0, 0x4144D0 |
| Save slot, load slot (core virtuals 27, 28) | 0x414740, 0x415230 |
| System part of common: write, read | 0x44FBD0, 0x450100 |
| "common" config tree, "unlock" block | 0x433B00, 0x401A80 |
| CG gallery flags: write, read | 0x471190, 0x471260 |
| Scene thumbnail flags: write, read | 0x486450, 0x486530 |
| Lua store and restore helper, `OutputData`, `InputData` | 0x43EFC0, 0x43E2A0, 0x43E410 |
| Volumes: bgm, se, voice write; voice read | 0x463EF0, 0x4649F0, 0x4689D0; 0x468B10 |
| Window manager: common write, slot write | 0x508630, 0x508750 |
| Window manager: slot read; message window slot read, shown test | 0x5087E0, 0x505F00, 0x41AB90 |
| Load slot: redraw of the last message after the windows are read; the saved engine state is kept (3 select, 7 map, 9 custom map, 10 custom state, else a plain redraw) | 0x415230 |
| Museum list: write, read | 0x4C8780, 0x4C3BB0 |
| Flag table: common write, read; slot write, read | 0x480CC0, 0x481000; 0x481370, 0x4816D0 |
| Chart: `set scene` handler, set scene (page clamp), mark block and its lines, `get scene` flag byte, clear current bits (called by the return to title), chart.db loader (a block lists the lines that start in it) | 0x418330, 0x480440, 0x481B60, 0x480C70, 0x4804A0, 0x47F4E0 |
| Slot system state: write, read | 0x450650, 0x450730 |
| Play-time block: singleton, write, read | 0x45BFE0, 0x45BEB0, 0x45BF40 |
| VM state: write, read | 0x44BAC0, 0x44BC60 |
| Object manager: write, read | 0x42C540, 0x42C6D0 |
| Colour adjustment: `color adjustment` command; manager set enabled, script colour, background colour, get the active one; tint of the character surface; operator dispatch; pixel functions for `*`, `+`, `-`, `/`, `&`, `^` | 0x418030; 0x454BE0, 0x42C3F0, 0x42C480, 0x42C510; 0x4FA740; 0x4935C0; 0x491400, 0x490FD0, 0x4914C0, 0x491540, 0x491740, 0x491870 |
| Slot viewer (reads the info record) | 0x4E2C10 |
| `buex_ds%02d.dat` writer | 0x4AEC20 |

The VM object at the probe point (`ebx`), as the probe spec reads it:

| Field | Offset |
| --- | --- |
| pc (from the code start, already past the instruction) | +0x08 |
| sp | +0x0C |
| stack (array of i32; argument n at `stack[sp+n]`) | +0x18 |
| String constants: offsets (u32 per entry, in UTF-16 units), text block, count | +0x6C, +0x70, +0x74 |
| Character names: offsets, block, count | +0x9C, +0xA0, +0xA4 |
| Messages: offsets, block, count | +0xA8, +0xAC, +0xB0 |

Fetch's out parameter, at `[esp+0x20]` at the probe point, points to the byte after the opcode (a message's kind, then its message and name indices).

The program only starts when its launcher `boot.exe` started it, and does not start under a debugger, so the probe starts `boot.exe` and attaches once the game runs:

```sh
wine python.exe probe.py --via 'Z:\game\boot.exe' --exe 'Z:\game\snskdl.exe' --cwd 'Z:\game' \
    --attach-after 4 --spec snskdl-2023.json --out original.json
```

Attaching after start-up misses the first calls of `boot` (the logo); compare with `--from`.

## Sound

How these fit together is in [../sound.md](../sound.md).

| What | Address |
| --- | --- |
| String lookup (string index to text) | 0x403F10 |
| BGM play (crossfade, same-name check) | 0x463DD0 |
| BGM selector play wrapper | 0x45AA50 |
| BGM fade-out start (also `bgm_stop`) | 0x4035B0 |
| Track start with fade-in | 0x463BB0 |
| Fade-in thread, fade-out thread | 0x462480, 0x462610 |
| BGM duck re-apply | 0x44CC80 |
| SE track create and register (0x2E, 0x32) | 0x464180 |
| SE stop by name, stop group | 0x464390, 0x464590 |
| Voice play and register (kind 4 or 5) | 0x467000 |
| Voice stop by name, stop by kind | 0x467250, 0x467450 |
| Voice per-frame update and BGM ducking | 0x466620 |
| Voice length for auto mode | 0x4684B0 |
| Apply volumes from `default volume` | 0x44E2F0 |
| Set track volume (decibel formula) | 0x44CB70 |
| Streaming thread (decode, refill, loop restart) | 0x463140 |
| Ogg header to wave format and length | 0x462EF0 |
| Resource manager build (8 classes) | 0x47E6A0 |
| Scan `X*.bsa`, `X*.mod`, `X*` folders | 0x469E70 |
| Save, load (BGM, looping SEs, looping voices) | 0x414740, 0x415230 |
| Scene reset (stops sounds) | 0x411B90 |
| Message window: cfg loader, position, draw (base), draw (parts) | 0x504D20, 0x5063E0, 0x505AC0, 0x506020 |
| Message window base picture: blend mode 0xD set in the loader; draw passes the window colour (`+0x84C` of the system object) as the tint; tinted blit (picture colour times tint, alpha times tint alpha) and its pixel blend | 0x504D20; 0x505AC0; 0x494330 (mode above 0xB), 0x4975C0, 0x491AF0 |
| Message window: per-frame reveal and click glyph, show/hide, set message, flush, clear | 0x505780, 0x505BB0, 0x5066D0, 0x506920, 0x506BC0 |
| Text object: constructor, init, render at position, next glyph, measure | 0x498AC0, 0x498CD0, 0x498D80, 0x499660, 0x4998E0 |
| Text: prohibited table, escape and tag reader, glyph rasteriser | 0x499B30, 0x499C40, 0x49AB40 |
| Font creation from the font settings | 0x443040 |
| Generic blit (mode, tint); strip frame select and init | 0x494330, 0x404400, 0x404430 |
| Select window: loader, item init, hit test, item draw, design number | 0x406000, 0x405E80, 0x405F90, 0x406050, 0x403DD0 |
| Game menu: load, draw | 0x5043C0, 0x5046D0 |
| Information window: load, draw | 0x5049E0, 0x504B10 |
| Extra window: load | 0x503D80 |
| Window base class: state word at +0x120 (bit 0 script hide, bit 1 temporary hide); show (vtable slot 0x50), temporary hide (slot 0x54) | 0x41A6F0, 0x41A710 |
| Title: begin, per-frame dispatch, phase begin, hover, draw | 0x412FF0, 0x413110, 0x407220, 0x407570, 0x4077D0 |
| Title hit table lookup, button mask test | 0x496650, 0x4966C0 |
| System sound by name (`check`, `done`, `cancel`) | 0x465D50 |
| VM reset, jump to label by name, return to title | 0x44A010, 0x44B240, 0x411730 |
| Open system screen by code, system-screen button dispatcher | 0x412640, 0x4129F0 |
| Config: layout factory, slider value from cursor, reset to defaults | 0x4D7320, 0x4D5400, 0x44E2F0 |
| Backlog: open from wheel up or PageUp, open screen by mode, result dispatcher | 0x40D3A0, 0x412640, 0x4129F0 |
| Backlog: input handler (wheel and page keys), message ring push, ring entry decode, ring count | 0x40BB60, 0x44B9C0, 0x44B790, 0x403EF0 |
| Backlog screen: init, hover and draw, click, scroll | 0x4CBAA0, 0x4CC120, 0x4CC560, 0x4CC750 |
| Backlog row text: draw text, draw name, bounding box; voice list play | 0x4CA160, 0x499080, 0x4997F0, 0x466940 |
| Museum: enter from the title, return, per-frame and back handler | 0x413E30, 0x413F50, 0x414110 |
| Museum: init, enter (mode buttons and locked frames), hover and draw, click, build a mode | 0x4C2EB0, 0x4C3110, 0x4C34B0, 0x4C3A00, 0x4C4680 |
| Museum: per-mode click, page rebuild, draw one thumb, close activity, leave | 0x4C5510, 0x4C5BA0, 0x4C6000, 0x4C6340, 0x4C65D0 |
| CG list: load `cg.dat`, seen write and read, unlock variants, prev and next CG, prev and next variant, percent | 0x470950, 0x471190 and 0x471260, 0x471660, 0x471860 and 0x471970, 0x471A90 and 0x471AF0, 0x471EF0 |
| CG viewer: open, per-frame hit and draw | 0x501A30, 0x501F60 |
| Command table builder (`map`, `custom map`, `auto save`, `state`, `title`, ...) | 0x40FA70 |
| `map` command, `custom map` command, `state` command | 0x417590, 0x417600, 0x417690 |
| Auto save (core virtual 0x134), snapshot with thumbnail (0x130) | 0x411F70, 0x411DF0 |
| Clear skip, clear auto | 0x411CC0, 0x411DB0 |
| Engine flag word getter (bit 1 skip, bit 2 auto; 0x32 tests bit 1), skip set (key handler, skip toggle), auto set | 0x4048C0; 0x40BB60, 0x40CB70; 0x40CC70 |
| Begin map, map click; begin custom map, custom map click, begin custom state | 0x413440, 0x413580; 0x413740, 0x413890, 0x413B00 |
| Per-frame state switch (hover in states 1, 3, 9); input event handler | 0x40B330, 0x40BB60 |
| Window show/hide toggle | 0x40D770 |
| Message routine shows the message window when hidden (virtual 0x4C tests, 0x50 sets) and sets the windows listed for key `mesg`; `window_show` (0x26) sets the window and its listed followers; `[follow window view]` reader. 屈辱3's `ktjk3.exe` (2021) has the same message code, the `mesg` key push at 0x4117CE | 0x410FB0 (call at 0x4112DC to 0x4112F5); 0x40E580; 0x416830 (window setup, reads the section) |
| Custom map phase object: vtable; begin, hover update, click, draw | 0x5771C4; 0x45C1C0, 0x45C280, 0x45C3D0, 0x4FA300 |
| Plain map phase begin (key list of `[map phase]`) | 0x4BE5E0 |
| Day and time block of the info window and slot viewer: cfg loader, draw | 0x4BE1F0, 0x4BE340 |
| Window factories (message, game menu, information, extra) and their failure messages; screen registration | 0x424D00, 0x424E40, 0x424F80, 0x4250C0; 0x416830 (window setup), 0x416F70 (screens) |
| Window base constructor (hold byte starts at 1), window list draw | 0x41A730, 0x41AA30 |
| Select item: init (frame and colour from the already-chosen flag), draw | 0x405E80, 0x406050 |
| Glyph code select (private-use codes) | 0x4989A0 |
| Per-frame auto countdown and click wait; message wait begin | 0x40B330; 0x411A80 |
| Blit mode above 11 with a colour (name tint) | 0x4975C0 |
| Button object: vtable, load by name, update, hover test, click feedback, select value | 0x578934, 0x4FB1C0, 0x4FB480, 0x4FB700, 0x4FB7B0, 0x42A100 |
| Layer kinds 0xA0 and 0xB0: creation | 0x42D390, 0x42D400 |
| Slot viewer draw (scene caption), slot viewer loader | 0x4E1280, 0x4E0BD0 |
| Scene name db: system initialiser that reads the key, loader, lookup | 0x44D6E0, 0x481BF0, 0x481DF0 |
| Label mark opcode sets the current label; label call and return | 0x44A120; 0x44BDC0, 0x44B2C0 |
| Text draw at an anchor with alignment, font creation | 0x446280, 0x443040 |
| Scene list: seen write and read, percent | 0x486450, 0x486530, vtable slot 0x38 |
| Scene replay: start next queued scene, enqueue or play, end of replay (opcode 0x36 negative), return from replay | 0x4C63C0, 0x4C6990, 0x40DF30, 0x413F50 |
| Scene playlist overlay: open, draw, click, step | 0x4C7C60, 0x4C7D30, 0x4C8290, 0x4C8AC0 |
| Scene click (play now or add), add to the shown list and thumbnail cache, list tab and play handling | 0x4C6990, 0x4C8580, 0x4C85F0, 0x4C8290 |
| Data slot writer (info record with local time, register ids 0 and 1 lookup) | 0x414740, 0x44B830 |
| bu editor: background thumbnails by page and place (flag byte 0 plain, 1 CG), picture to JPEG writer, `random bg` command (the name list) | 0x4A56A0, 0x445AB0, 0x4179C0 |
| BGM room: select track, set volume | 0x4C5960, 0x4C5B00 |
| bgv layout object: init, hover, draw, click | 0x49B990, 0x49C780, 0x49D390, 0x49D900 |
| bu editor: start, exit, wheel; strip percent | 0x4A15B0, 0x4A2660, 0x4A2810, 0x44F0A0 |
| bu editor: switch sub screen (0 voice setting, 1 background, 2 characters, 3 message, 4 data store), click dispatch by sub screen | 0x4A2DB0, 0x4A2660 |
| bu editor sub screens: background select load, characters load, message edit load, data store load | 0x4A4C00, 0x4A74F0, 0x4AA720, 0x4AD7D0 |
| bu data store: click, draw, thumbnail read, store (write a slot file), load (wrapper), state read, text records (read, write), image output | 0x4AE6D0, 0x4AE430, 0x4AEA30, 0x4B0070, 0x4AEC20, 0x4AF000, 0x4AFEC0, 0x4B0780, 0x4B08D0 |
| Dress state of the system object: write, read (the last part of a data store file and of a slot) | 0x450830, 0x450A60 |
| Dress screen: vtable, init, hover, click and close, load buttons, load costume records, preview, leave a character | 0x577A94, 0x4E77D0, 0x4E79B0, 0x4E7C30, 0x4E7D10, 0x4E8280, 0x4E8BE0, 0x4EB330 |
| Dress preview gate: register lookup by id (0x64 plus the character) when no live picture gives a pose | 0x4E8BE0; 0x44B830 |
| Core openers: config, status, backlog, free sight, dress | 0x40D230, 0x40D2F0, 0x40D3A0, 0x40D3F0, 0x40D650 |
| Open a screen by mode (button or key), scripted open, result dispatcher | 0x412640, 0x412870, 0x4129F0 |
| Status screen: vtable, init, hover and draw, click | 0x5779C4, 0x4F27E0, 0x4F33A0, 0x4F3740 |
| Status page: inventory vtable, init (load), draw (base and slots by condition), hover and click (empty) | 0x57EF84, 0x4EFE90, 0x4F0050, 0x4ECF40 and 0x4ECF50 |
| Layout resource lookup; condition and expression evaluator | 0x47BA20, 0x45C880 |
| Free-sight screen: vtable, init, hover and draw, click, wheel, cfg load | 0x577B24, 0x4EC8F0, 0x4EC9E0, 0x4ECDA0, 0x4ECE20, 0x4ECE50 |
| View control: cfg load, hit, set preset, click, sync knob from a picture; tall picture shift, fixed position lookup | 0x4CBA10, 0x4CB640, 0x4CB950, 0x4CB9C0, 0x4CB520; 0x4FA780, 0x44F4C0 |
| Input events (right button and Tab 0x10001, left click 0x10000, F6 0x10019, F7 0x1001A): handler; window procedure with the key and mouse tables | 0x40BB60; 0x447860 |
| Windows hide (core virtual 0xD8), show (0xD4), clear skip bit (0x124), clear auto bit (0x12C) | 0x40DE30, 0x40DD20, 0x411CC0, 0x411DB0 |
| Mouse messages: left down is the click event (no release case), wheel up and down events, per-key events; input handler wheel step | 0x447860; 0x40BB60 |
| View control: set position by delta, clamp, knob offset, position from the pointer; free-sight and dress wheel handlers | 0x4CB9C0, 0x408070, 0x4080B0, 0x4080F0; 0x4ECE20, 0x4E7CD0 |
| View control class: vtable (wheel is slot 0x1C); wheel up and down events (step 0.05 from the float constants at 0x57FC44 and 0x57FC40; in the log mode the step is the signed `bsxx.ini` byte instead) | 0x5773B8; 0x40BB60 |
| Backlog: scroll by a float step, knob clip fields | 0x4CC750; 0x4CC120 |
| Default settings (effect word from the core value, layer actions, volumes), and where the core value is built | 0x44E2F0; 0x44D6E0 (system initialiser, stores 0x80001D97 and the cfg additions) |
| CG percent (variants unlocked over all, as doubles times 100.0), per page and per CG counts, prev and next CG | 0x471EF0, 0x471F30, 0x471F80, 0x471FF0, 0x4720B0; 0x471860, 0x471970 |
| Scene percent (seen over all as doubles times 100.0) | 0x4868C0 |
| Strip percent (costumes seen over all, floor) and the `floor` helper | 0x44F0A0, 0x54A590 |
| Named command `達成率` (kinds `cg`, `scene`, `strip`; others 0) | 0x418100 |
| Status conditions: postfix evaluator, operand value, condition parser; slot draw by the evaluator result | 0x45C880, 0x45C7E0, 0x45C6A0; 0x4F0050 |
| Expression reader: list builder, next token (`&&` 0x209, `\|\|` 0x20A, compare tokens 0x201 to 0x208), pop rules per level (`* / %`, `+ -`, `& \|`, compare, `&&`, `\|\|`, `)`) | 0x48DB70, 0x48DE50; 0x48E900, 0x48E960, 0x48E9D0, 0x48EA50, 0x48EAC0, 0x48EB30, 0x48EB90 |
| Message text expander (`\A`, `\B`) and its two getters; environment defaults (hero names) and the `bsxx.ini` reader; call that loads the ini | 0x44F7C0; 0x44CCF0, 0x44CCE0; 0x43C320, 0x43C510; 0x44D5C0 |
| Message set (text, name, face); message opcode; picture loader by name (solids, then files) | 0x5066D0; 0x410FB0; 0x444C40 |
| Select window: vtable, hover update, item vtable, item hover test, pick-count read, item open | 0x57715C, 0x406A80; 0x57713C, 0x405F90; 0x403D70; 0x406360 |
| `is animeted` handler, `ActionType` handler; layer action level test; settings word (bit 1 skip, bit 2 auto) | 0x417870, 0x417840; 0x4046E0; 0x4048C0 |
| View look-at mode: set target, camera table lookup, layer name for a layer number; camera table loader | 0x45BBD0, 0x45BA70, 0x42C390; 0x44C7B0 |
| CG gallery: slot draw (numbers: total first from the right, slash, unlocked), page rebuild | 0x4C6000, 0x4C6640 |
| CG thumbnails: worker (picture by name, cache file, else compose variant 0 and write the cache), compose, layer list builder with the `:` tag, slot state machine | 0x454E10, 0x454C10, 0x455070, 0x455810 |
| CG list vtable: name getter (strips `*`), compose variant, unlocked test, variant count, current variant index | 0x471CD0, 0x471BA0, 0x4717A0, 0x471ED0, 0x471D50 |
| Layer object classes of the `:` tag (cut-in 0xB, steam 0x10, cut-in steam 0x11, 0x12) | 0x42CC20, 0x42D150, 0x42D210, 0x42D2D0 |
| CG viewer: click, set picture, effect bit tests for the switches (cut-in, steam, jerk) | 0x502A00, 0x502DD0; 0x404710, 0x404730, 0x404770 |
| Config layout screen (extended): begin, hover and draw, click, initialise | 0x4D8EA0, 0x4D9230, 0x4D9930, 0x4D9B30 |
| Config control base: hover frames (disabled 4, on 3, rest 1, hover 2), disabled test (master bit off), on test | 0x4D4E60, 0x4D5020, 0x4D4FB0 |
| Window procedure Escape (key 0x1B sends the close message), close handler with the quit box | 0x447860, 0x40DC70 |
| Held-Ctrl start: the Ctrl handler tests `skip unread` or the read byte kept at message show (this+0x6C70); the owner sees Ctrl skip unread text anyway, so the runtime does not apply the test to a held skip (Guess) | 0x40BB60, 0x410FB0 |
| Mouse events: left down 0x10000 (with the chord byte and the right button 0x1000B), right down 0x10001 (delayed behind the chord check), Tab and Enter map to 0x10001 and 0x10000 | 0x447860, 0x448810 |
| Classic config: slider setter (channels 0 to 6), sub screen draw (copy of the parent, then the base with its own alpha) | 0x4CDA90, 0x4CE330 |
| Backlog: wheel step from the settings byte at +0x74 (events 0x10006 and 0x10007), knob start and length (`+0x698`, `+0x69C`, ratio `lines / total` at `+0x690`), row set (text then name run), voice list play | 0x40BB60, 0x4CC750, 0x4CBAA0 (init), 0x4CC120 (draw and hit), 0x499080, 0x466940 |
| `bsxx.ini` four bytes: reader (+0x74 to +0x77, u16 at +0x78 and +0x7A) and the defaults of the base constructor | 0x43C510, 0x43C7E0, 0x43C820, 0x43C320 |
| Select item: init (told only whether it was picked: flag 0 or 1), draw (frame, tint, icon) | 0x405E80, 0x406050 |
| Slot viewer text colour: loader sets 0 to white | 0x4E0BD0 |
| `bsxx.cfg` reader (std::map of sections), section get (reused), key store (last duplicate wins), key getter, exact wide-char name compare | 0x476DA0, 0x477560, 0x477870, 0x476550, 0x404190, 0x425C80, 0x4029B0 |
| Layout (brace) reader: object, value, string and key (quotes `"` or `'`, raw text), whitespace and `;` comment skip, member lookup (first match), exact compare, `true/false/null` helper | 0x434EA0, 0x434CE0, 0x434750, 0x434680, 0x4345B0, 0x4340B0, 0x4346D0 |
| Main loop (`Sleep(1)`, no frame limit) and GDI present | 0x446CA0, 0x490630 |
| Reset defaults: text speed `+0x844`, auto speed `+0x848` (0.5, constant at 0x57FB34) | 0x44E2F0 |
| System settings block of `common.dat` (offsets in the system object: full screen `+0x834`, wipe `+0x83C`, speeds `+0x844`, `+0x848`, window colour `+0x84C`, layer mask `+0x850`, effects `+0x854`, auto mode `+0x858`, cease skip `+0x859`, skip unread `+0x85A`, voice mode `+0x85B`); writer, reader; full screen setter; voice manager writer and reader (per entry key, voice, background voice); common file written by the core release and the slot save | 0x44FBD0, 0x450100; 0x447630; 0x4689D0, 0x468B10; 0x40B270, 0x414740 |
| Rule picture: file loader keeps the picture's own size; kernels 3 and 4 walk bytes linearly; transition dispatcher | 0x492140, 0x444C40; 0x439FB0, 0x43A000; 0x461530 |
| Picture classes: draw of plain, parts, cut-in, steam and character layers; load with the extra pictures; script start at load; thumbnail mask | 0x5006B0; 0x500210, 0x5019D0, 0x500280, 0x500DD0; 0x500320; 0x500E10; 0x500910 |
| CG viewer: background voice volume bar | 0x5031A0 |
| Picture opacity: blitter reads the byte at `+0x68`; header opacity set; action alpha apply; image object draw and vtable | 0x494330; 0x492640; 0x501620; 0x5006B0, 0x57857C |
| Voice manager: per-frame ducking (no speaker filter), play (one record per name prefix, message track `+0x18`, loop track `+0x38`, track reused), stop by prefix | 0x466620; 0x467000, 0x469070; 0x467250 |
| Tall picture shift (bustup vtable 0x57870C slot 0x70; first part height and offset; floor; added to y) | 0x4FA780; 0x429B40 |
| Fixed position table: cfg read (`pose signature`, default `abc` at 0x57A968, keys `fixed position%02d%c` for characters 1 to 9), lookup by character number and pose letter with the default as fallback | 0x44D6E0 (the loader holding `free-sight screen`); 0x44F4C0 |
| Layer script attach (casts to the parts class; kinds 2, 0xB, 0x10, 0x11, 0x12 are parts, others log `変更できないlayerです`) and the parts creators | 0x42BD60, 0x501380; 0x42EB70, 0x42EC80, 0x42F0C0, 0x42F1D0, 0x42F2E0 |
| Camera anchor name (only the bustup object returns one; key from name chars 0 to 4 and 9) | 0x42C390, 0x4299C0, 0x45BA70 |
| Museum wheel handlers (vtable 0x57D374 slots 0x6C and 0x70; mode 2 CG viewer, 3 scene step, 4 bu background and characters), scene step, bu wheel | 0x4C4400, 0x4C4530; 0x4C8AC0; 0x4A2810 |
| Layer list dirty-rect redraw (core virtual, no direct caller) | 0x410640 |
| Skip and Ctrl: Ctrl key-down (0x11) sends event 0x1000B; its handler starts skip (needs state 1, bit mask 0xF1 clear, `skip unread` or the message read); per-frame poll that ends a held skip when Ctrl and both buttons are up | 0x447860; 0x40BB60; 0x411D00 |
| Skip button handler (state 1, bit mask 0xF7 clear, sets the skip bit, stops voices, plays `done`) | 0x40CB70 |
| Mouse: left down with the right button held starts skip (event 0x1000B), with the middle button the hide event 0x10008; wheel up 0x10006 and down 0x10007; click 0x10000 stops skip at a running script | 0x447860; 0x40BB60 |
| Message show routine: read byte per message (`skip unread` or read, else stops skip), voice list start (voice manager kind 4, skip flag passed), auto time from the longest voice | 0x410FB0 (called from the engine step, opcode 0x1D); voice manager start 0x467000, stop 0x467450, length 0x4684B0 |
| Message wait reached: skip ends it at once (voices stop, state 0), else auto timer starts | 0x411A80 |
| Message end: stops the kind-4 voices (the only stop on the message path; the show routine stops none), clears the state | 0x411B90 |
| Clear the skip bit (called by the show routine for a message that is not read); held-skip poll | 0x411CC0; 0x411D00 |
| Voice manager: per-actor entries from `[config screen]` (`voiceNN` key, `mask`, `voice`, `bgv`, and `voice ex ...`; flag word starts as all ones), entry lookup by the name's two-character key, flag toggle, re-apply, play (entry volume times group volume; started only when entry mask and flag word share a bit and the skip argument is 0) | 0x468C60; 0x468FE0; 0x4685D0; 0x468790; 0x469070 |
| Voice button handler (needs state 1, skip and auto bits clear, nothing playing; replays every held voice, sets the playing byte +0x735 that a per-frame check clears) | 0x40CD80; 0x467120; 0x40B330 |
| Game menu button state code (0 normal, 2 on, 3 disabled; the draw base is 0x405190): skip, auto, voice, quick save and hold style, fire, view, disabled in replay | 0x405460, 0x405500, 0x4055A0, 0x405610, 0x405680, 0x405730, 0x4057A0 |
| `[system button]` line to button (five items, window name of four letters or more); divide a cfg value at commas, spaces and tabs (the same code in `ingk2dl.exe` at the same addresses, and in `kss.exe`) | 0x412260; 0x476A40 |
| Game menu button factory (id to state class: 0 skip, 1 auto, 2 voice, 3 and 4 quick save and load 0x405680, 5, 6 and 8 save, load and status 0x405610, 7, 9, 11, 13 to 17 plain base, 10 dress by `enable in replay mode` (plain or 0x405610), 12 fire 0x4057A0, 18 to 20 view 0x405730); button name and id table | 0x408280; 0x416BE0 |
| Open gates of config and similar screens (state 1, 3, 9, 10 with a flag, 7 or 6, state bits 3 to 7 clear, button state below 2) | 0x40D160, 0x40CF90 |
| Config reset button (control 124, case 0x7C): defaults, BGM controller, voice manager re-apply; no per-actor value is set | 0x4129F0 (calls 0x44E2F0, 0x45ABB0, 0x468790) |
| Mouse chords: the third `bsxx.ini` byte (+0x76, default 1) gates left-with-right (skip) and left-with-middle (hide) in the left-down case | 0x447860 (case 0x201), reader 0x43C510 |
| Choice and map phase: skip and auto saved, cleared, restored (`cease skip` drops skip from the saved copy) | 0x412DD0 |
| BGM selector: map load from `bgmselect db` (list items of two names, key first), play wrapper that maps the name when the option field is nonzero (the 0x2C and load paths call it; title and BGM room do not), replay of the stored BGM after the selector changes (config pick, load, reset 0x7C) | 0x45A710; 0x45AA50; 0x45ABB0 (map singleton 0x45AC20) |
| Notice windows: load of `[notice]`, add a name (called from the achievement command), show, per-frame step of one and of all, any shown, draw in the presenter | 0x45E0F0; 0x45E3E0 (from 0x401D73); 0x45DD50; 0x45DE20, 0x45E560; 0x45E020; 0x4613F0 |
| Font maker (size, weight, face, font file), glyph outline at a scale, one-bit text writer and its width | 0x443040; 0x4449E0; 0x499300, 0x499580 |
| Command handlers: `sync`; `pan`; `pcall`; `pts`; `set levelmeter`; `get object count`; `clear object`; pan of a voice prefix in the voice manager | 0x4177E0; 0x417DD0; 0x4183F0; 0x418750; 0x418A50; 0x418B10; 0x418C10; 0x4679C0 |
| Layer list: take a node from the pool, put a node before the end mark, move to the tail, delete (unlinks the node and its children), look up by number | 0x497B90, 0x497D80, 0x498040, 0x497800, 0x4980B0 |
| Automatic hiding of a window; message window: draw of the pictures and of the text, set a message of a group | 0x41A7D0; 0x505AC0, 0x506020, 0x5066D0 |
