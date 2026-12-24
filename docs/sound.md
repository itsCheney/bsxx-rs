# Sound

How the engine plays sound, as read from the engine of 侵蝕 (2023, see [builds/snskdl-2023.md](builds/snskdl-2023.md)) and checked against how the script of 淫獄の放課後 (also `BSXScript 3.3`) uses the opcodes. The code is in `crates/bsxx-audio`; its two test files are synthetic tones.

How sure:

- **Read**: read from the engine program.
- **Scripts**: from how the scripts use it.
- **Files**: seen in a game's files.

What was not read is listed in [guesses.md](guesses.md), and only there.

## Opcodes

Arguments are stack slots as in [vm.md](vm.md). Strings are string-table indices. No sound opcode leaves a value or blocks the VM; the script goes on the next frame. No wait mode of 0x35 is about sound: nothing waits for a BGM, an effect or a voice to end. (Read)

0x2E to 0x31 are the **looping** sounds. The one-shot effect is 0x32, and message voices are not started by a sound opcode at all but by the message opcode (0x1D).

| Opcode | Name | Arguments | What it does |
| --- | --- | --- | --- |
| 0x2C | `bgm_play` | i fade, s file | Plays a BGM, crossfading from the current one. |
| 0x2D | `bgm_stop` | i fade | Fades the BGM out. |
| 0x2E | `loop_se_start` | s name | Starts a looping effect. |
| 0x2F | `loop_se_stop` | s name, or negative | Stops one looping effect, or all of them. |
| 0x30 | `loop_voice_start` | s name | Starts a looping background voice. |
| 0x31 | `loop_voice_stop` | s name, or negative | Stops one looping voice, or all of them. |
| 0x32 | `sound_play` | s name, i repeat | Plays an effect. |
| 0x3E | `preload_voice` | inline list of strings | Asks the voice manager for placeholder voices. |

**0x2C.** `fade` is in tenths of a second; 0 and 1 mean no fade (the engine compares the seconds against 0.1 strictly). A leading `*` in the name is dropped and means play once; otherwise the BGM loops forever. The script uses `*eyecatch` with fade 0 and bgm02 to bgm12 with fade 5. The string index is stored as the current BGM before anything else, even if the file is missing. If the same BGM is already playing, nothing happens. If the name is not indexed, a log line is written and the old BGM goes on. Otherwise the old track fades out while the new one fades in over the same time (a crossfade; the BGM manager alternates between two tracks), or with no fade the old one stops and the new one starts at full volume. (Read, Scripts)

**BGM selector.** The config screen's selector (0 normal, 1 alternative; saved in `common.dat`) is read by the 0x2C wrapper. With it nonzero, the requested name (after the `*`) is looked up in a name-to-name map, case sensitive; a hit plays the mapped name, a miss plays the name unchanged. The log line is `BGMSelector : old -> new`. The map comes from the db named by `[main window] bgmselect db` in the cfg (Read). In 屈辱3 it is a brace file whose `set` list holds `["bgm07", "bgm13"]` pairs: first name is the normal one, second the alternative (Files). A short or non-text pair is skipped with a log line. (Read)

The script state keeps the requested name, so the slot save stores the unmapped index, and a load plays it through the selector again. The title screen's `bgm name` and the BGM room's tracks go straight to the player and skip the map. When the config screen (or its reset button) stores a new selector value, the engine replays the current BGM by its requested name through the wrapper with no fade, so the change is heard at once; the same name already playing does nothing. (Read) `bsxx-audio` models it (`set_bgm_map`, `set_bgm_selector`, `bgm_play_direct`); the session loads the map when sound is attached.

**0x2D.** Clears the current BGM and fades the track out; with a fade of 0.1 s or less it stops at once. The script always passes 5. (Read, Scripts)

**0x2E.** The engine keeps an ordered set of looping effect names. A name already in the set starts nothing; otherwise it is added (before the file is tried) and the file plays in the `bgs` group, looping forever, with no fade. The script uses names in the 092xx range. (Read, Scripts)

**0x2F.** A negative argument clears the set and stops every track of the `bgs` group; the script passes -1 521 times out of 522. A name removes it and stops the tracks with exactly that name. (Read, Scripts)

**0x30.** Starts a looping background voice ("bgv", kind 5, loops forever). The name goes into a map of looping voices. The map is keyed by the first two UTF-16 units of the name (the character prefix) and holds the string index of the name; a second voice with the same prefix replaces the entry (Read). `bsxx-audio` keys it the same way (by the prefix of the name). The voice manager keeps one looping track for each prefix and loads the new file into it (a message voice has its own track in the same record), so a second looping voice of the same character replaces the running one, which starts over, and a stop by name finds the entry by the prefix (Read). The script uses names like `01_01999_061`, 1212 times. There is no skip check on this opcode. (Read, Scripts)

**0x31.** A negative argument stops all kind-5 voices and clears the map (986 of 1007 calls); a name stops that voice. (Read, Scripts)

**0x32.** The second argument is the track's loop counter: 0 plays once, N above 0 repeats N more times, negative loops forever. It also picks the group: 0 and up is `se`, negative is `bgs`, the same group as 0x2E. The script always passes 0. Each call makes a new track; a new effect does not stop an earlier one and there is no limit on how many play. The engine skips the opcode while the skip bit of its flag word is set. That bit is bit 1 of the engine's state word (Read): the skip button and the Ctrl and mouse-chord starts set it, a message that is not read clears it (see [runtime.md](runtime.md#skip-and-the-mouse)); auto mode has bit 2. (Read, Scripts)

**0x3E.** Inline: a count and that many string indices. The script always has one, `01_99999_999` to `05_99999_999`, in start-up code. For each name the engine calls the voice manager as for a message voice (kind 4). Whether this loads, plays or only registers is not known; `bsxx-audio` only logs it. Skipped while the skip bit is set. (Read for the call, UNKNOWN for the purpose)

**Message voices (0x1D).** For each voice name in a message the engine starts a kind-4 voice, once, passing the skip bit (bit 1 of the state word): the voice is loaded, and starts only when the skip bit is clear and the actor's switch is on. The actor is found from the first two characters of the name (the `voiceNN` keys of `[config screen]`, each with a mask bit, a voice volume and a bgv volume; a prefix with no key uses the `voice ex` entry); a voice is started when its mask and the voice manager's flag word share a bit. It then asks for the voice's total length and sets the auto-advance wait from it (seconds times 1000). That is the only link between sound and script flow. Nothing is stopped when a message starts. The end of a message (a click or the auto wait), skip, a scene reset and a return to the title stop the message voices (Read). (Read)

**Pan.** The command `pan` gives a side to all voices of a character, by the first two characters of their names; running voices follow at once and later ones start with it. The near side keeps its level and the far side is silent (Read: the value goes to the buffer's own pan setting, -10000 or 10000 hundredths of a decibel). The settings are in the slot files.

## Files and lookup

The engine builds one index per resource class by scanning the game folder: `bgm`, `bgs`, `voice`, `se` (and graphics, movie and others). For each class `X`, in this order:

1. top-level files starting with `X` and ending in `.bsa`;
2. then those ending in `.mod` (also `BSAr`);
3. then folders starting with `X`, every file below them (loose files).

So `bgm.bsa`, `bgm2.bsa`, `bgm_ex.mod` and a folder `bgm` all feed the `bgm` index. The match is a plain prefix match: the `se` class would take a `setting.bsa` too. (Read)

The key of a file is its name cut at the first dot (`bgm02.ogg` is `bgm02`); scripts give no extension. The compare is exact, so case counts. A name found twice is logged and the later one replaces the earlier: last scanned wins. `.link` entries are aliases; `bsxx-audio` skips them. A name that is not indexed gives a log line and the command is ignored, with no error for the script. (Read)

Sound is Ogg Vorbis (the engine links libogg and libvorbis and does its own page reading). Entries are stored uncompressed: the engine opens the archive, seeks to the entry offset and hands the file to the decoder, which stops at the end of the Ogg stream. Loose files are read from the start. The `bgs` class has no user among the opcodes (the loop group of the same name uses the `se` files). (Read)

In the crate, `GameSounds::scan` builds the index from a `GameFiles` and reads the bytes on demand; `MemoryFiles` is a plain map for tests.

## Output, decoding, loops

The engine uses DirectSound 8 and plays each file at its own rate and channel count, 16-bit, mono or stereo. Every track has a worker thread and a 4-second ring buffer, refilled a second at a time. The length of a file is the granule position of its last page over the sample rate. (Read)

There are no loop points: no `LOOPSTART` or comment parsing exists. A loop is the whole file. At the end of the stream the loop counter decides: 0 finishes, above 0 counts down and restarts, below 0 restarts forever. A restart resets the Ogg state, seeks back to the start of the entry, reads the headers again and goes on feeding the same buffer, so it is seamless apart from encoder padding. (Read)

Loop counts by caller: BGM forever unless `*`; 0x2E forever; 0x32 as given; 0x30 forever; message voices once. Looped sounds last until stopped, a scene reset, or a load. (Read)

`bsxx-audio` decodes with a pure Rust Vorbis decoder and mixes to stereo `f32` at a rate of the caller's choice (mono goes to both channels, a third channel and up are dropped, resampling is linear). This is our model, not the engine's; the engine makes no mixing choices of its own beyond DirectSound's.

## Volume

Volumes are floats from 0 to 1. The config file `bsxx.cfg` has a `default volume` section with the keys `bgm`, `attenuated bgm`, `se`, `bgs`, `voice` and `bgv`; the config screen changes them and runs the same apply function again. 淫獄の放課後 ships `bgm = 0.5`, `se = 0.75`, `bgs = 0.75`, `voice = 1`, `bgv = 0.75` and `attenuated bgm = 0.5`; its comments call `bgs` ambient sound and say the ducked BGM is master × bgm × attenuated bgm. `bsxx-audio` does not read the file; that is left to the cfg reader. (Read for the keys, Files for the values)

| Group | Used by | Config key |
| --- | --- | --- |
| BGM | 0x2C | `bgm`, times `attenuated bgm` while ducked |
| `se` | 0x32 with repeat 0 and up | `se` |
| `bgs` | 0x2E, 0x32 with a negative repeat | `bgs` |
| voice (kind 4) | message voices | `voice` times the speaker's own volume |
| bgv (kind 5) | 0x30 | `bgv` times the speaker's own volume |

There is a global master multiplier that starts at 1.0 and multiplies every track when a volume is applied. The config screen's master slider sets it, and `common.dat` keeps it (item 26, see [saves.md](saves.md)). Each voice also carries a per-speaker volume from the config screen's `voiceNN` entries. (Read)

The engine turns a track's gain (master times factor) into DirectSound attenuation in hundredths of a decibel: 0 gives -10000 (silence), anything else `2000 * log10(gain)` cut toward zero and kept within -10000 and 0. So the setting is a linear amplitude and the output is quantized to whole hundredths of a dB. `bsxx-audio::volume` does the same and the mixer applies it to every track. (Read)

While a fade runs, a volume change only stores the new base; the fade uses it at its next step. (Read)

**Fades.** A fade-in or fade-out is a thread that wakes every 100 ms and sets the volume from the time elapsed since the start: `t / T` for a fade-in, `1 - t / T` for a fade-out, times the base and master, through the formula above. So the curve is linear in amplitude and steps every 100 ms. A fade-in starts at silence; at the end the volume is the normal one. A fade-out ends by stopping the track. A fade of 100 ms or less is no fade. (Read)

**Ducking.** A per-frame check in the voice manager looks for playing voices. While any message voice or looping voice plays, the BGM volume is `bgm * attenuated bgm`; otherwise `bgm`. It is a step and is applied to both BGM tracks when it changes. The UI calls the factor "bgm attenuation rate". The check walks the message voice entries and then the looping voice map and stops at the first one that plays; it has no speaker or kind filter (Read).

**Window focus.** The buffers have global focus unless the config key `disable global focus` (section `system`) says otherwise, so by default sound goes on when the window is not active. (Read)

## Save state

The save file stores, after the other engine fields: the current BGM string index (-1 for none; the one 0x2C stored), the set of looping effects (count, indices), and the map of looping voices (count, then key and value pairs). Not saved: playback position, fades, one-shot effects, message voices and volumes. (Read)

On load the engine resets sound (which also sets the current BGM to none), then plays the BGM with fade 0, starts each looping effect and each looping voice again. (Read)

The file layout around these fields is in [saves.md](saves.md).

`Sound::state` and `Sound::restore` do the same with names; turning names into the string indices of a save file is up to the save code.

## In the crate

| Module | What it holds |
| --- | --- |
| `decode` | `Decoder` (streaming Ogg Vorbis), the `Source` trait, `duration_secs`. |
| `volume` | `to_db100`, `db100_to_amp`, `Volumes`. |
| `mixer` | `Mixer`: tracks, loops, resampling, fades. Time moves only when frames are rendered, so runs are deterministic. |
| `files` | `Class`, `SoundFiles`, `GameSounds`, `MemoryFiles`. |
| `sound` | `Sound`: one method per opcode, ducking, save state, a log of what happened. |

Fade steps count from the fade's own start, not from a global clock. `Sound::render` refreshes volumes and ducking every 10 ms of output, so the result does not depend on the buffer size.

## Not known yet

- The meaning of the second value in the looping-voice map, and exactly which voices duck the BGM.
- What 0x3E does with its `NN_99999_999` names.
- What the `bgs` index is used for.
- Whether Lua code (0x41) touches sound.
- When finished one-shot tracks are freed.

## Checked on game files

淫獄の放課後: `bgm.bsa` (20 files), `se.bsa` and `sesys.bsa` (336 names together; `sesys` lands in the `se` index through the prefix match), `Voice01.bsa` to `Voice05.bsa` (13,418 names, in per-scene folders such as `00001/01_00001_001.ogg`). No `bgs` archive. Every entry checked is an uncompressed `.ogg` starting with `OggS`, and `bsxx-tool sound` mixes a BGM, an effect and a voice with the expected length and level.
