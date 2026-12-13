# Command line

`bsxx-tool <command> ...`

A game path may be a folder or a package disc image (`.iso`); images are read in place. A file argument may also go through an image: `bsxx-tool ls kss.iso/Graphics.bsa`, `bsxx-tool text kss.iso/bsxx.dat`. The game folder is the one holding `bsxx.dat`, wherever it sits in the image. Names ignore case and accept `\` or `/`.

| Command | What it does |
| --- | --- |
| `ls <archive>` | Lists the files of a `BSAr` archive with offset and size. |
| `extract <archive> <dir> [filter]` | Extracts files, or only those whose path contains `filter`. |
| `png <file> <dir>` | Decodes a `BSS-Graphics` file, or every frame of a composition, to PNG. |
| `script <file>` | Shows a script's header, tables, the first strings of each table and an opcode count. |
| `text <file>` | Prints the messages in code order, with the speaker's name. |
| `dis <file>` | Lists the instructions with their operand bytes. |
| `check <dir\|iso>` | Opens every archive of the game, then decodes every image and script in them and every loose one. Prints counts and the first errors. |
| `files <dir\|iso>` | Lists every file of the game with its size. |
| `cat <dir\|iso> <file>` | Writes one file of the game to stdout, for example to hash it: `bsxx-tool cat kss.iso kss.exe \| sha256sum`. |
| `sounds <dir\|iso> [class]` | Lists the sound names the engine would index for each class (`bgm`, `bgs`, `voice`, `se`), or one class, with the archive or loose file each comes from. |
| `sound <dir\|iso> <class> <name> <out.wav> [seconds]` | Mixes one sound once through the mixer and writes a 16-bit stereo 44100 Hz WAV. The length is the file's by default, at most 600 s. |
| `run <file> [max] [--trace FILE]` | Runs a script headless from its `boot` label and logs each engine opcode with its arguments. Stops at the first choice, a quit, or after `max` engine opcodes (100,000 by default). `--trace` also writes the calls as a [trace](trace.md). |
| `snap <dir\|iso> [options] -o out.png` | Runs the game headless with the [runtime](runtime.md) and writes the screen as a PNG. `--clicks N` clicks through N message or click waits, taking the first choice at a menu (0 by default); `--ms T` runs T more virtual milliseconds at the end (0); `--size WxH` sets the screen size (default: `width` and `height` of `[main window]` in the game's `bsxx.cfg`, else 800x600); `--trace FILE` writes the calls as a trace; `--wav FILE` also mixes the sound of the run (the sound opcodes, through `bsxx-audio`, clocked by the virtual time) and writes it as a 16-bit stereo 44100 Hz WAV; `--load FILE` loads a slot file (and the `common.dat` next to it, if there is one) before running, so the picture shows the saved scene; a save made for another script is refused (see [saves.md](saves.md)); `--title N` presses the title screen's button N (0 op, 1 start, 2 load, 3 museum, 4 config, 5 quit) the first time the title is open, instead of clicking in the middle (the run goes on past `--clicks` until it is pressed, up to 50 phases); `--open NAME` opens an engine screen (`save` or `load`) as `open NAME` does in a script; `--saves DIR` sets the folder of the save files for it and reads the `common.dat` there; `--mouse X,Y` moves the pointer to a point of the screen and `--click X,Y` clicks there (clicks first, then the pointer move); `--font FILE` names the font file that draws the message text (the game names a system face it does not ship, so a Japanese system font is looked for when this is left out). Windows that are on are drawn over the scene. Prints the events (messages, choices, unsupported things) as it goes. |
| `save <file> [--script S] [--gen Y]` | Decodes a [save file](saves.md): `common.dat` (layout guessed) or a slot `no###`, and prints the fields compactly. With `--script` (a `bsxx.dat`, a game folder or an image) it checks the file's hash against the script's code and fails when they differ. `--gen 2014`, `2018` or `2022` sets the generation of a slot file instead of guessing it. |
| `diff <expected> <actual> [options]` | Compares two [traces](trace.md) call by call and exits with 1 when they differ. Options: `--ignore tick,script,pc,args,result`, `--only` and `--skip` (call names or kinds), `--from call[:arg]`, `--window N` (200), `--show N` (12), `--max N` (1), `--leftovers`, `--no-squash`. |
