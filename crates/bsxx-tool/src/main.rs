//! `bsxx-tool`: inspect and extract BSXX game files.

use bsxx_audio::{Class, GameSounds, Group, Mixer, SoundFiles};
use bsxx_format::game::{self, GameFile, GameFiles};
use bsxx_format::{bsa, bsg, save, script};
use bsxx_runtime::trace::trace_call;
use bsxx_trace::{Call, Producer, Trace};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

/// `println!` that hands a closed pipe back as an error instead of
/// panicking.
macro_rules! out {
    ($($t:tt)*) => {{
        use std::io::Write;
        writeln!(std::io::stdout().lock(), $($t)*)?
    }};
}

macro_rules! outp {
    ($($t:tt)*) => {{
        use std::io::Write;
        write!(std::io::stdout().lock(), $($t)*)?
    }};
}

const USAGE: &str = "\
usage: bsxx-tool <command> ...
  Wherever a game folder or file is named, a package disc image (.iso) works
  too, and a file may sit inside one: kss.iso/bsxx.dat.
  ls <archive>                       list the files in a BSAr archive
  extract <archive> <dir> [filter]   extract files (path contains filter)
  png <file> <dir>                   decode a BSS-Graphics file or composition to PNG
  script <file>                      header and tables of a BSXScript file
  text <file>                        messages in code order
  dis <file>                         list the instructions
  check <dir|iso>                    open every archive in the game and decode
                                     every image and script in them
  files <dir|iso>                    list every file of the game with its size
  cat <dir|iso> <file>               write one file of the game to stdout
  sounds <dir|iso> [class]           list the sound names of each class
                                     (bgm, bgs, voice, se) and where they come from
  sound <dir|iso> <class> <name> <out.wav> [seconds]
                                     mix one sound to a 16-bit stereo 44100 Hz WAV
  run <file> [max] [--trace FILE]    run a script headless from its boot label,
                                     logging engine opcodes; stops at the first
                                     choice, a quit, or after max engine opcodes;
                                     --trace writes the calls as a trace
  snap <dir|iso> [options] [--load slot-file] [--open screen] [--saves dir]
       [--then step] [--until map] [--mouse X,Y] [--click X,Y] [--pick X,Y] [--title N] [--museum N]
       [--museum-click X,Y] [--museum-mouse X,Y] [--wheel N] [--no-windows]
       [--font file] [--wav out.wav] -o out.png
                                     run the game headless and write the screen as
                                     a PNG. Options: --clicks N (messages and
                                     waits to click through, 0) --ms T (more
                                     milliseconds to run at the end, 0) --size WxH
                                     (from bsxx.cfg, else 800x600) --trace FILE; --font FILE is the
                                     font that draws the message text (a system
                                     Japanese font is looked for otherwise)
  save <file> [--script S] [--gen Y] decode a save file (common.dat or a slot
                                     no###); S is a bsxx.dat, game folder or
                                     disc image whose script hash is checked;
                                     Y (2012, 2014, 2016, 2018, 2020, 2022) forces the generation
                                     of a slot file
  diff <expected> <actual> [options] compare two traces call by call; exit 1 if
                                     they differ. Options: --ignore F,.. (tick,
                                     script,pc,args,result) --only C,.. --skip
                                     C,.. --from call[:arg] --window N --show N
                                     --max N --leftovers --no-squash";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut a: Vec<&str> = args.iter().map(String::as_str).collect();
    if a.first() == Some(&"diff") {
        return diff_command(&a[1..]);
    }
    if a.first() == Some(&"snap") {
        return match snap(&a[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::FAILURE
            }
        };
    }
    if a.first() == Some(&"save") {
        return match save_command(&a[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::FAILURE
            }
        };
    }
    let mut trace = None;
    if a.first() == Some(&"run") {
        if let Some(i) = a.iter().position(|x| *x == "--trace") {
            match a.get(i + 1) {
                Some(f) => trace = Some(Path::new(*f)),
                None => {
                    eprintln!("{USAGE}");
                    return ExitCode::from(2);
                }
            }
            a.drain(i..i + 2);
        }
    }
    let res = match a.as_slice() {
        ["ls", arc] => ls(Path::new(arc)),
        ["extract", arc, dir] => extract(Path::new(arc), Path::new(dir), ""),
        ["extract", arc, dir, filter] => extract(Path::new(arc), Path::new(dir), filter),
        ["png", file, dir] => png(Path::new(file), Path::new(dir)),
        ["script", file] => script_info(Path::new(file)),
        ["text", file] => text(Path::new(file)),
        ["dis", file] => dis(Path::new(file)),
        ["check", dir] => check(Path::new(dir)),
        ["files", dir] => files(Path::new(dir)),
        ["cat", dir, file] => cat(Path::new(dir), file),
        ["sounds", dir] => sounds(Path::new(dir), None),
        ["sounds", dir, class] => sounds(Path::new(dir), Some(class)),
        ["sound", dir, class, name, out] => {
            sound(Path::new(dir), class, name, Path::new(out), None)
        }
        ["sound", dir, class, name, out, secs] => {
            sound(Path::new(dir), class, name, Path::new(out), Some(secs))
        }
        ["run", file] => run(Path::new(file), 100_000, trace),
        ["run", file, max] => match max.parse() {
            Ok(m) => run(Path::new(file), m, trace),
            Err(_) => {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
        },
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match res {
        Ok(()) => ExitCode::SUCCESS,
        // Output piped into `head` and the like.
        Err(e)
            if e.downcast_ref::<std::io::Error>()
                .is_some_and(|e| e.kind() == std::io::ErrorKind::BrokenPipe) =>
        {
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

type Res = Result<(), Box<dyn std::error::Error>>;

/// Opens the file a command line names, on disk or inside an image.
fn open_arg(path: &Path) -> Result<GameFile, Box<dyn std::error::Error>> {
    let (game, name) = game::resolve(path)?;
    if name.is_empty() {
        return Err(format!("{} is not a file", path.display()).into());
    }
    Ok(game.open_file(&name)?)
}

fn read_arg(path: &Path) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let mut data = Vec::new();
    std::io::Read::read_to_end(&mut open_arg(path)?, &mut data)?;
    Ok(data)
}

fn ls(arc: &Path) -> Res {
    let a = bsa::Archive::from_reader(open_arg(arc)?)?;
    out!("version {}, {} files", a.index.version, a.entries().len());
    for e in a.entries() {
        out!("{:>10x} {:>10} {}", e.offset, e.size, e.path);
    }
    Ok(())
}

fn extract(arc: &Path, dir: &Path, filter: &str) -> Res {
    let mut a = bsa::Archive::from_reader(open_arg(arc)?)?;
    let entries: Vec<_> = a
        .entries()
        .iter()
        .filter(|e| e.path.contains(filter))
        .cloned()
        .collect();
    for e in &entries {
        let out = dir.join(&e.path);
        if let Some(p) = out.parent() {
            fs::create_dir_all(p)?;
        }
        fs::write(&out, a.read(e)?)?;
    }
    out!("extracted {} files", entries.len());
    Ok(())
}

fn write_png(path: &Path, img: &bsg::Image) -> Res {
    let file = fs::File::create(path)?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), img.width, img.height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(&img.rgba)?;
    Ok(())
}

fn png(file: &Path, dir: &Path) -> Res {
    let data = read_arg(file)?;
    fs::create_dir_all(dir)?;
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    for (i, at) in bsg::frames(&data)?.into_iter().enumerate() {
        let img = bsg::decode_at(&data, at)?;
        let out = dir.join(format!("{stem}#{i:03}.png"));
        write_png(&out, &img)?;
        out!(
            "{} {}x{} at ({}, {})",
            out.display(),
            img.width,
            img.height,
            img.offset_x,
            img.offset_y
        );
    }
    Ok(())
}

fn load_script(file: &Path) -> Result<script::Script, Box<dyn std::error::Error>> {
    Ok(script::Script::parse(read_arg(file)?)?)
}

fn script_info(file: &Path) -> Res {
    let s = load_script(file)?;
    out!("BSXScript {}.{}", s.version.0, s.version.1);
    outp!("header 0x10..0x38:");
    for at in (0x10..0x38).step_by(4) {
        outp!(" {:x}", s.header_field(at).unwrap_or(0));
    }
    out!();
    out!(
        "stack {} slots, {} registers, {} @ / {} # / {} float variables{}",
        s.stack_size,
        s.registers,
        s.globals,
        s.variables,
        s.floats,
        if s.inverted { ", stored inverted" } else { "" }
    );
    out!("entries after the header: {:x?}", s.header_entries);
    out!("code at {:#x}, {} bytes", s.code_offset, s.code_size);
    for (n, t) in s.tables.iter().enumerate() {
        out!(
            "table {n}: list {:#x} ({} bytes), block {:#x} ({} bytes)",
            t.list_offset,
            t.list_size,
            t.block_offset,
            t.block_size
        );
        if n == 0 {
            for i in 0..(t.list_size / 8).min(3) {
                out!(
                    "  {i}: {}",
                    s.label_name(i).unwrap_or_else(|e| e.to_string())
                );
            }
        } else {
            for i in 0..s.string_count(n).min(3) {
                out!(
                    "  {i}: {}",
                    s.string(n, i).unwrap_or_else(|e| e.to_string())
                );
            }
        }
    }
    let mut counts: BTreeMap<u8, usize> = BTreeMap::new();
    let mut bad = None;
    for ins in s.instructions() {
        match ins {
            Ok(i) => *counts.entry(i.opcode).or_default() += 1,
            Err(e) => bad = Some(e),
        }
    }
    outp!("opcodes:");
    for (op, n) in &counts {
        outp!(" {op:02x}x{n}");
    }
    out!();
    if let Some(e) = bad {
        out!("stopped: {e}");
    }
    Ok(())
}

fn text(file: &Path) -> Res {
    let s = load_script(file)?;
    for ins in s.instructions() {
        let ins = ins?;
        if let Some((_, msg, name)) = ins.message() {
            let name = match name {
                Some(n) => format!("【{}】", s.name(n as usize)?),
                None => String::new(),
            };
            out!("{}{}", name, s.message(msg as usize)?);
        }
    }
    Ok(())
}

fn dis(file: &Path) -> Res {
    let s = load_script(file)?;
    for ins in s.instructions() {
        let ins = ins?;
        outp!("{:08x}  {:02x}", ins.offset, ins.opcode);
        for b in ins.operands {
            outp!(" {b:02x}");
        }
        out!();
    }
    Ok(())
}

#[derive(Default)]
struct Tally {
    archives: usize,
    files: usize,
    images: usize,
    scripts: usize,
    script_versions: BTreeMap<(u8, u8), usize>,
    archive_versions: BTreeMap<u16, usize>,
    image_kinds: BTreeMap<String, usize>,
    empty_compositions: usize,
    labels: usize,
    other: BTreeMap<String, usize>,
    errors: Vec<String>,
}

fn check(dir: &Path) -> Res {
    let game = GameFiles::open(dir)?;
    out!("game files: {}", game.describe());
    let mut t = Tally::default();
    for info in game.files()? {
        let name = info.path;
        let mut f = game.open_file(&name)?;
        let mut head = [0u8; 16];
        if std::io::Read::read_exact(&mut f, &mut head).is_err() {
            continue;
        }
        if head.starts_with(b"BSAr") {
            match game.archive(&name) {
                Ok(mut a) => {
                    t.archives += 1;
                    *t.archive_versions.entry(a.index.version).or_default() += 1;
                    for e in a.entries().to_vec() {
                        match a.read(&e) {
                            Ok(d) => check_data(&mut t, &format!("{name}:{}", e.path), &d),
                            Err(err) => t.errors.push(format!("{name}:{}: {err}", e.path)),
                        }
                    }
                }
                Err(e) => t.errors.push(format!("{name}: {e}")),
            }
        } else if bsg::is_bsg(&head) || script::version(&head).is_some() {
            check_data(&mut t, &name, &game.read(&name)?);
        }
    }
    out!(
        "{} archives {:?}, {} files in them or loose, {} images, {} scripts {:?}",
        t.archives,
        t.archive_versions,
        t.files,
        t.images,
        t.scripts,
        t.script_versions
    );
    out!("image frames by colour/compression: {:?}", t.image_kinds);
    if t.empty_compositions > 0 {
        out!("{} compositions with no frames", t.empty_compositions);
    }
    out!("{} labels, each marked in the code where listed", t.labels);
    out!("other kinds: {:?}", t.other);
    out!("{} errors", t.errors.len());
    for e in t.errors.iter().take(50) {
        out!("  {e}");
    }
    Ok(())
}

fn check_data(t: &mut Tally, name: &str, data: &[u8]) {
    t.files += 1;
    if bsg::is_bsg(data) {
        t.images += 1;
        let res = bsg::frames(data).and_then(|fr| {
            if fr.is_empty() {
                t.empty_compositions += 1;
            }
            fr.into_iter().try_for_each(|at| {
                let h = bsg::Header::parse_at(data, at)?;
                let palette = match (h.color, h.palette_offset) {
                    (bsg::ColorMode::Indexed, None) => " without palette",
                    _ => "",
                };
                let kind = format!("{:?}{palette}/{:?}", h.color, h.compression);
                *t.image_kinds.entry(kind).or_default() += 1;
                bsg::decode_at(data, at).map(|_| ())
            })
        });
        if let Err(e) = res {
            t.errors.push(format!("{name}: {e}"));
        }
    } else if bsg::is_picture(data) {
        t.images += 1;
        *t.image_kinds.entry("bitmap".into()).or_default() += 1;
        if let Err(e) = bsg::decode_all(data) {
            t.errors.push(format!("{name}: {e}"));
        }
    } else if let Some(version) = script::version(data) {
        t.scripts += 1;
        *t.script_versions.entry(version).or_default() += 1;
        let res = script::Script::parse(data.to_vec()).and_then(|s| {
            let labels = s.labels()?;
            t.labels += labels.len();
            for ins in s.instructions() {
                let ins = ins?;
                if ins.opcode == 0x38 {
                    // A label mark: its entry must point here.
                    let n = u32::from_le_bytes(ins.operands[..4].try_into().unwrap()) as usize;
                    if labels.get(n).map(|l| l.0 as usize) != Some(ins.offset) {
                        return Err(bsxx_format::Error::Invalid(format!(
                            "label {n} is marked at {:#x} but listed elsewhere",
                            ins.offset
                        )));
                    }
                }
                if let Some((_, m, n)) = ins.message() {
                    s.message(m as usize)?;
                    if let Some(n) = n {
                        s.name(n as usize)?;
                    }
                }
            }
            Ok(())
        });
        if let Err(e) = res {
            t.errors.push(format!("{name}: {e}"));
        }
    } else {
        let kind: String = data
            .iter()
            .take(4)
            .map(|&b| if b.is_ascii_graphic() { b as char } else { '.' })
            .collect();
        let ext = Path::new(name)
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        *t.other.entry(format!("{ext}:{kind}")).or_default() += 1;
    }
}

fn files(dir: &Path) -> Res {
    let game = GameFiles::open(dir)?;
    for f in game.files()? {
        out!("{:>12} {}", f.size, f.path);
    }
    Ok(())
}

fn cat(dir: &Path, file: &str) -> Res {
    let game = GameFiles::open(dir)?;
    let mut f = game.open_file(file)?;
    let mut stdout = std::io::stdout().lock();
    std::io::copy(&mut f, &mut stdout)?;
    Ok(())
}

fn parse_class(s: &str) -> Result<Class, Box<dyn std::error::Error>> {
    Class::from_prefix(s)
        .ok_or_else(|| format!("unknown sound class {s} (bgm, bgs, voice, se)").into())
}

fn sounds(dir: &Path, class: Option<&str>) -> Res {
    let game = GameFiles::open(dir)?;
    let index = GameSounds::scan(&game)?;
    let classes = match class {
        Some(c) => vec![parse_class(c)?],
        None => Class::ALL.to_vec(),
    };
    for class in classes {
        let names: Vec<&str> = index.names(class).collect();
        out!("{} ({} names)", class.prefix(), names.len());
        for n in names {
            out!("  {:<24} {}", n, index.source_of(class, n).unwrap_or(""));
        }
    }
    Ok(())
}

/// Mixes one sound through the mixer, once, and writes it as a WAV file.
fn sound(dir: &Path, class: &str, name: &str, out: &Path, secs: Option<&&str>) -> Res {
    const RATE: u32 = 44100;
    let class = parse_class(class)?;
    let game = GameFiles::open(dir)?;
    let index = GameSounds::scan(&game)?;
    let data = index
        .find(class, name)
        .ok_or_else(|| format!("no {} sound named {name}", class.prefix()))?;
    let secs = match secs {
        Some(s) => s.parse::<f32>().map_err(|_| format!("bad seconds {s}"))?,
        None => bsxx_audio::decode::duration_secs(&data).unwrap_or(1.0),
    }
    .clamp(0.0, 600.0);
    let mut mixer = Mixer::new(RATE);
    mixer.play(Group::Se, name, None, data, 0, 1.0, 0)?;
    let frames = (secs * RATE as f32) as usize;
    let mut pcm = Vec::with_capacity(frames * 4);
    let mut buf = vec![0.0f32; 2 * 4096];
    let mut left = frames;
    while left > 0 {
        let n = left.min(4096);
        mixer.render(&mut buf[..n * 2]);
        for s in &buf[..n * 2] {
            pcm.extend_from_slice(&((s * 32767.0).round() as i16).to_le_bytes());
        }
        left -= n;
    }
    write_wav(out, RATE, &pcm)?;
    out!("{}: {frames} frames, {secs:.2} s", out.display());
    Ok(())
}

/// Writes 16-bit stereo PCM (little-endian bytes) as a WAV file.
fn write_wav(out: &Path, rate: u32, pcm: &[u8]) -> Res {
    let mut wav = Vec::with_capacity(44 + pcm.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(&(rate * 4).to_le_bytes());
    wav.extend_from_slice(&4u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    wav.extend_from_slice(pcm);
    fs::write(out, wav)?;
    Ok(())
}

/// Shows the stack arguments of an engine opcode.
fn engine_args(vm: &bsxx_vm::Vm, args: &[bsxx_vm::opcodes::Arg]) -> String {
    use bsxx_vm::opcodes::Arg;
    let mut out = Vec::new();
    for (i, a) in args.iter().enumerate() {
        let v = vm.arg(i + 1).unwrap_or(0);
        out.push(match a {
            Arg::Int => v.to_string(),
            Arg::StrOrStop if v < 0 => v.to_string(),
            Arg::Str | Arg::StrOrStop => match vm.string(v) {
                Some(s) => format!("{s:?}"),
                None => format!("<string {v}>"),
            },
        });
    }
    out.join(", ")
}

fn run(file: &Path, max: usize, trace: Option<&Path>) -> Res {
    let mut calls = Vec::new();
    let res = run_script(file, max, trace.is_some().then_some(&mut calls));
    if let Some(path) = trace {
        let t = Trace {
            producer: Producer {
                kind: "runtime".into(),
                name: "bsxx-tool run".into(),
                version: env!("CARGO_PKG_VERSION").into(),
            },
            game: None,
            notes: vec![format!("run <script> {max}")],
            calls,
        };
        fs::write(path, t.to_json())?;
    }
    res
}

fn run_script(file: &Path, max: usize, mut trace: Option<&mut Vec<Call>>) -> Res {
    use bsxx_vm::{opcodes, Fetched, Vm};
    let s = load_script(file)?;
    let mut vm = Vm::new(s)?;
    let mut engine = 0;
    while engine < max {
        let pc = vm.pc;
        let fetched = vm.fetch()?;
        if let Some(t) = trace.as_mut() {
            t.push(trace_call(&vm, &fetched));
        }
        match fetched {
            Fetched::Label(n) => {
                out!("{pc:08x} label {}", vm.script().label_name(n as usize)?);
                continue;
            }
            Fetched::Message(m) => {
                let name = if m.name >= 0 {
                    vm.script().name(m.name as usize)?
                } else {
                    String::new()
                };
                let text = vm.script().message(m.message as usize)?;
                let short: String = text.chars().take(12).collect();
                out!("{pc:08x} message {} [{}] {}...", m.message, name, short);
            }
            Fetched::Engine { opcode: 0x34, .. } => {
                out!("{pc:08x} select: {:?}", vm.choices);
                out!("stopped at the first choice");
                return Ok(());
            }
            Fetched::Engine { opcode, operands } => {
                let (name, args) = opcodes::engine_opcode(opcode).unwrap_or(("?", &[]));
                let mut line = format!("{pc:08x} {name}({})", engine_args(&vm, args));
                if !operands.is_empty() {
                    line.push_str(&format!(" {operands:02x?}"));
                }
                out!("{line}");
            }
            Fetched::Reset => out!("{pc:08x} reset"),
            Fetched::Quit | Fetched::Close => {
                out!("{pc:08x} quit");
                return Ok(());
            }
        }
        engine += 1;
    }
    out!("stopped after {max} engine opcodes");
    Ok(())
}

/// The name of a layer kind (see `SlotObject::kind`).
fn kind_name(kind: u32) -> String {
    match kind {
        1 => "background".into(),
        0x81 => "silhouette".into(),
        2 => "parts object".into(),
        3 => "bustup".into(),
        0xE0.. => format!("screen effect {}", kind - 0xE0),
        k => format!("kind {k}"),
    }
}

/// A colour adjustment operator as text: its char code, or none for 0.
fn op_char(op: u32) -> String {
    match char::from_u32(op) {
        Some(c) if op != 0 => format!("'{c}'"),
        _ => "none".into(),
    }
}

/// `columns x rows` of each table.
fn table_sizes(t: &[bsxx_format::save::TableCells]) -> String {
    let sizes: Vec<String> = t
        .iter()
        .map(|t| format!("{}x{}", t.columns, t.rows))
        .collect();
    sizes.join(" ")
}

fn save_command(a: &[&str]) -> Res {
    let mut file = None;
    let mut script_arg = None;
    let mut gen = None;
    let mut i = 0;
    while i < a.len() {
        match a[i] {
            "--script" | "--gen" => {
                let v = *a.get(i + 1).ok_or("missing value")?;
                if a[i] == "--script" {
                    script_arg = Some(v);
                } else {
                    gen = Some(
                        save::SaveGeneration::parse(v)
                            .ok_or("generation is 2014, 2016, 2018, 2020 or 2022")?,
                    );
                }
                i += 2;
            }
            f if file.is_none() => {
                file = Some(f);
                i += 1;
            }
            _ => return Err("usage: save <file> [--script S] [--gen Y]".into()),
        }
    }
    let file = file.ok_or("usage: save <file> [--script S] [--gen Y]")?;
    let data = read_arg(Path::new(file))?;
    let name = Path::new(file)
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let is_slot_name = name.len() > 2
        && name.starts_with("no")
        && name[2..]
            .trim_start_matches('-')
            .chars()
            .all(|c| c.is_ascii_digit());
    let hash: [u8; 32];
    if name.ends_with("common.dat") || (!is_slot_name && save::CommonLayout::guess(&data).is_ok()) {
        let l = save::CommonLayout::guess(&data)?;
        let c = save::CommonSave::read(&data, &l)?;
        hash = c.hash;
        out!(
            "common.dat, {} bytes, hash {}",
            data.len(),
            save::hash_text(&c.hash)
        );
        out!(
            "layout (detected): generation {}, {} option types, {} voice characters, {} windows",
            l.generation,
            l.option_types,
            l.voice_chars,
            l.windows
        );
        out!(
            "last slot {}, sort {}, liquid {}, bg colour {:#010x}, option flags {:#010x}",
            c.last_slot,
            c.slot_sort,
            c.liquid,
            c.message_bg_color,
            c.option_flags
        );
        out!(
            "settings: full screen {}, 838 {}, wipe {}, text speed {}, auto speed {}, layer mask {:#x}, modes (auto, cease, unread, voice) {:?}, bgm selector {}",
            c.full_screen,
            c.unknown_838,
            c.wipe,
            c.text_speed,
            c.auto_speed,
            c.layer_actions,
            c.mode_bytes,
            c.bgm_selector
        );
        out!("option types {:?}", c.option_types);
        let groups: Vec<String> = c
            .costume_seen
            .iter()
            .map(|g| format!("{}/{}", g.iter().filter(|&&b| b != 0).count(), g.len()))
            .collect();
        out!("costume tables (seen/total) {}", groups.join(" "));
        let set = |v: &[u8]| v.iter().filter(|&&b| b != 0).count();
        out!(
            "choice flags {} ({} set), read flags {} ({} set), cg.dat {} ({} set), scene.dat {} ({} set)",
            c.choice_flags.len(),
            set(&c.choice_flags),
            c.read_flags.len(),
            set(&c.read_flags),
            c.cg_seen.len(),
            set(&c.cg_seen),
            c.scene_seen.len(),
            set(&c.scene_seen)
        );
        out!("@ variables {:?}", c.globals);
        if let Some(l) = &c.lua {
            out!("Lua common data {:?}", l.text());
        }
        out!(
            "volumes: master {}, bgm {}/{}, se {}, bgs {}, voice {}, bgv {}",
            c.master_volume,
            c.bgm_volume,
            c.bgm_attenuated_volume,
            c.se_volume,
            c.bgs_volume,
            c.voice_volume,
            c.bgv_volume
        );
        let vm: Vec<String> = c
            .voice_map
            .iter()
            .map(|(k, a, b)| format!("{}={a}/{b}", String::from_utf16_lossy(k)))
            .collect();
        out!(
            "voice map {}; voice 0x68 {}, 0x70/0x74 {:?}",
            vm.join(" "),
            c.unknown_voice_68,
            c.unknown_voice_70
        );
        out!(
            "window flags {:?}, museum lists {:?}, flag table {}",
            c.window_flags,
            c.museum.iter().map(Vec::len).collect::<Vec<_>>(),
            c.flag_table.count
        );
        if !c.switches.is_empty() {
            out!("switch bytes {:?}", c.switches);
        }
        if let Some(t) = &c.tables {
            out!("common data tables {}", table_sizes(t));
        }
        if let Some(u) = &c.unlock {
            out!("unlock: {} entries", u.len());
        }
        if c.write() != data {
            out!("warning: writing it back does not give the same bytes");
        }
    } else {
        let l = match gen {
            Some(g) => save::SlotLayout::new(g),
            None => save::SlotLayout::guess(&data)?,
        };
        let s = save::SlotSave::read(&data, &l)?;
        hash = s.hash;
        out!(
            "slot file, {} bytes, hash {}",
            data.len(),
            save::hash_text(&s.hash)
        );
        out!(
            "layout{}: generation {}",
            if gen.is_some() { "" } else { " (detected)" },
            l.generation
        );
        out!(
            "date {} {}, registers {} {}, flags {:#x}, label index {}",
            s.info.date,
            s.info.time,
            s.info.register0,
            s.info.register1,
            s.info.flags,
            s.info.label
        );
        out!("text {:?}", s.info.text);
        out!("thumbnail {} bytes", s.thumbnail.len());
        out!("play time block {:?}", s.play_time);
        out!(
            "ui mode {}, text {:?}, byte {}, counters {:?}, costume tables {}",
            s.ui_mode,
            String::from_utf16_lossy(&s.unknown_text),
            s.unknown_byte,
            s.counters,
            s.costume_stage.len()
        );
        let v = &s.vm;
        out!(
            "vm: pc {:#x}, sp {}, stack {}, registers {:?}, variables {} , label {:?}, pending {:?}, select operand {}, choices {}",
            v.pc,
            v.sp,
            v.stack.len(),
            v.registers,
            v.variables.len(),
            v.label,
            v.pending,
            v.select_operand,
            v.choices.len()
        );
        let ring: Vec<i32> = v.message_ring.iter().copied().filter(|&x| x >= 0).collect();
        out!(
            "message ring: last {:#x}, start {}, write {}, {} filled {:x?}",
            v.last_message,
            v.ring_start,
            v.ring_write,
            ring.len(),
            ring
        );
        if let Some(t) = &s.tables {
            out!("private data tables {}", table_sizes(t));
        }
        if let Some(l) = &s.lua {
            out!("Lua private data {:?}", l.text());
        }
        out!(
            "core byte {}, bgm index {}, looping se {:?}, looping voices {}, pan {}",
            s.sync_messages,
            s.bgm_index,
            s.looping_se,
            s.looping_voices.len(),
            s.pan_map.len()
        );
        match &s.layers {
            Some(l) => {
                let c = &l.colour;
                out!(
                    "colour adjust: {}, script op {} {:#010x}, background op {} {:#010x}",
                    if c.enabled != 0 { "on" } else { "off" },
                    op_char(c.script.0),
                    c.script.1,
                    op_char(c.background.0),
                    c.background.1
                );
                out!("layers: {} objects", l.objects.len());
                for (n, o) in l.objects.iter().enumerate() {
                    let b = &o.payload.base;
                    let anim = match &o.payload.extra {
                        None => String::new(),
                        Some(save::ObjectExtra::Anim {
                            elapsed_ms,
                            running,
                            ..
                        }) => format!(", anim running {running} elapsed {elapsed_ms} ms"),
                        Some(save::ObjectExtra::Custom(v)) => format!(", custom {v}"),
                    };
                    let effect = if o.kind >= 0xE0 {
                        format!(", params {} {}", o.param1, o.param2)
                    } else {
                        String::new()
                    };
                    out!(
                        "  layer {n} {:?}: {}, visibility {:#x}, x {} y {}, cell {}x{}, alpha {}, scale {}, frame {}, blend {}{effect}{anim}",
                        o.name,
                        kind_name(o.kind),
                        o.visibility,
                        b.x,
                        b.y,
                        b.cell_width,
                        b.cell_height,
                        b.alpha,
                        b.scale,
                        b.frame,
                        b.blend
                    );
                }
                out!(
                    "windows {:?}, flag words {:?}, flag table {}",
                    l.windows.iter().map(|w| w.state).collect::<Vec<_>>(),
                    l.flag_words,
                    l.flag_table.count
                );
            }
            None => out!(
                "layers, windows and flag table: {} bytes, not decoded",
                s.raw_rest.len()
            ),
        }
        if s.write() != data {
            out!("warning: writing it back does not give the same bytes");
        }
    }
    if let Some(sp) = script_arg {
        let (game, mut name) = game::resolve(Path::new(sp))?;
        if name.is_empty() {
            name = "bsxx.dat".into();
        }
        let script = script::Script::parse(game.read(&name)?)?;
        let want = script.save_hash();
        out!(
            "script hash {}: {}",
            save::hash_text(&want),
            if want == hash {
                "matches"
            } else {
                "DOES NOT MATCH"
            }
        );
        if want != hash {
            return Err("the save belongs to another build of the script".into());
        }
    }
    Ok(())
}

fn diff_command(a: &[&str]) -> ExitCode {
    match diff_run(a) {
        Ok(same) => {
            if same {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        Err(e) => {
            eprintln!("bsxx-tool: {e}");
            ExitCode::from(2)
        }
    }
}

fn diff_run(a: &[&str]) -> std::result::Result<bool, Box<dyn std::error::Error>> {
    use bsxx_trace::diff::{diff, Fields, Projection, Walk};
    let (mut files, mut p, mut walk) = (Vec::new(), Projection::default(), Walk::default());
    p.squash = true;
    let list = |v: &str| -> Vec<String> {
        v.split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    };
    let mut it = a.iter();
    while let Some(&arg) = it.next() {
        let mut value = || it.next().copied().ok_or(format!("{arg} needs a value"));
        match arg {
            "--ignore" => p.ignore = Fields::parse(value()?)?,
            "--only" => p.only = list(value()?),
            "--skip" => p.skip = list(value()?),
            "--from" => p.from = Some(value()?.to_string()),
            "--window" => walk.window = value()?.parse()?,
            "--show" => walk.show = value()?.parse()?,
            "--max" => walk.max = value()?.parse()?,
            "--leftovers" => p.leftovers = true,
            "--no-squash" => p.squash = false,
            f if f.starts_with("--") => return Err(format!("unknown option {f}").into()),
            f => files.push(f),
        }
    }
    let [expected, actual] = files[..] else {
        return Err("diff needs two trace files: <expected> <actual>".into());
    };
    let read = |f: &str| -> std::result::Result<Trace, Box<dyn std::error::Error>> {
        Trace::from_json(&fs::read_to_string(f)?).map_err(|e| format!("{f}: {e}").into())
    };
    let report = diff(&read(expected)?.calls, &read(actual)?.calls, &p, walk);
    outp!("{report}");
    Ok(report.same())
}

/// Longest stretch of virtual time `snap` lets a script run before it gives
/// up on it reaching a click or a choice.
const SNAP_PHASE_MS: u64 = 600_000;
/// Most phases `--title` runs while it waits for the title to open.
const TITLE_ROUNDS: u32 = 50;
/// Most phases `--until map` runs while it waits for the map.
const MAP_ROUNDS: u32 = 20_000;

/// Whether `snap` runs another phase: `--clicks` of them, and while a
/// `--title` press is still waiting, up to `TITLE_ROUNDS`.
fn snap_wants_round(round: u32, clicks: u32, title_pending: bool) -> bool {
    round < clicks || (title_pending && round < TITLE_ROUNDS)
}

fn event_line(e: &bsxx_runtime::session::Event) -> String {
    use bsxx_runtime::session::Event;
    match e {
        Event::Message { name, text } => {
            let short: String = text.chars().take(24).collect();
            format!("message [{}] {short}", name.as_deref().unwrap_or(""))
        }
        Event::Select(list) => {
            let items: Vec<String> = list.iter().map(|(k, t)| format!("{k}:{t}")).collect();
            format!("select {}", items.join(" | "))
        }
        Event::Unsupported(s) => format!("unsupported: {s}"),
        other => format!("{other:?}"),
    }
}

/// A Japanese font of the system for the message text, if one is found.
/// The game names a face of the system that is not part of its files.
fn system_font() -> Option<Vec<u8>> {
    const PATHS: [&str; 6] = [
        "C:\\Windows\\Fonts\\msmincho.ttc",
        "C:\\Windows\\Fonts\\msgothic.ttc",
        "/usr/share/fonts/opentype/ipafont-mincho/ipam.ttf",
        "/usr/share/fonts/opentype/ipafont-gothic/ipag.ttf",
        "/usr/share/fonts/truetype/fonts-japanese-mincho.ttf",
        "/usr/share/fonts/truetype/fonts-japanese-gothic.ttf",
    ];
    PATHS.iter().find_map(|p| fs::read(p).ok())
}

fn snap(a: &[&str]) -> Res {
    use bsxx_runtime::picture::GameAssets;
    use bsxx_runtime::session::{Config, Session, Stop};
    let (mut dir, mut out, mut trace, mut font) = (None, None, None, None);
    let (mut wav, mut load) = (None, None);
    let mut title_button = None::<usize>;
    let mut museum_button = None::<usize>;
    let mut museum_clicks: Vec<(i32, i32)> = Vec::new();
    let mut museum_mouse = None::<(i32, i32)>;
    let mut wheel = 0i32;
    let mut until_map = false;
    let mut no_windows = false;
    let (mut open, mut saves, mut mouse) = (None, None, None::<(i32, i32)>);
    let mut screen_clicks: Vec<(i32, i32)> = Vec::new();
    // Clicks for the map phases after the first one, in order.
    let mut later_picks: std::collections::VecDeque<(i32, i32)> = Default::default();
    let mut then: Vec<&str> = Vec::new();
    let (mut clicks, mut ms, mut size) = (0u32, 0u64, None::<(u32, u32)>);
    let mut it = a.iter();
    while let Some(&arg) = it.next() {
        let mut value = || it.next().copied().ok_or(format!("{arg} needs a value"));
        match arg {
            "-o" => out = Some(value()?),
            "--clicks" => clicks = value()?.parse()?,
            "--ms" => ms = value()?.parse()?,
            "--trace" => trace = Some(value()?),
            "--font" => font = Some(value()?),
            "--wav" => wav = Some(value()?),
            "--load" => load = Some(value()?),
            "--title" => title_button = Some(value()?.parse()?),
            "--museum" => museum_button = Some(value()?.parse()?),
            "--museum-click" | "--museum-mouse" => {
                let v = value()?;
                let (x, y) = v.split_once(',').ok_or(format!("{arg} is X,Y"))?;
                let p = (x.trim().parse()?, y.trim().parse()?);
                if arg == "--museum-mouse" {
                    museum_mouse = Some(p);
                } else {
                    museum_clicks.push(p);
                }
            }
            "--wheel" => wheel = value()?.parse()?,
            "--open" => open = Some(value()?),
            "--then" => then.push(value()?),
            "--until" => match value()? {
                "map" => until_map = true,
                other => return Err(format!("--until {other}: only `map` is known").into()),
            },
            "--saves" => saves = Some(value()?),
            "--no-windows" => no_windows = true,
            "--mouse" | "--click" | "--pick" => {
                let v = value()?;
                let (x, y) = v.split_once(',').ok_or(format!("{arg} is X,Y"))?;
                let p = (x.trim().parse()?, y.trim().parse()?);
                if arg == "--mouse" {
                    mouse = Some(p);
                } else if arg == "--pick" {
                    later_picks.push_back(p);
                } else {
                    screen_clicks.push(p);
                }
            }
            "--size" => {
                let v = value()?;
                let (w, h) = v.split_once(['x', 'X']).ok_or("--size is WxH")?;
                size = Some((w.parse()?, h.parse()?));
            }
            f if f.starts_with('-') => return Err(format!("unknown option {f}").into()),
            f => dir = Some(f),
        }
    }
    let (Some(dir), Some(out)) = (dir, out) else {
        return Err("snap needs a game folder or image and -o out.png".into());
    };
    let (game, name) = game::resolve(Path::new(dir))?;
    if !name.is_empty() {
        return Err(format!("{dir} is not a game folder or image").into());
    }
    let index = match wav {
        Some(_) => Some(bsxx_audio::GameSounds::scan(&game)?),
        None => None,
    };
    let dat = game.read("bsxx.dat")?;
    let vm = bsxx_vm::Vm::new(script::Script::parse(dat)?)?;
    // Without --size the screen size is the game's own ([main window] of
    // bsxx.cfg), else 800x600.
    let size = size.unwrap_or_else(|| {
        let from_cfg = game.config().ok().and_then(|c| {
            let m = c.section("main window")?;
            Some((
                u32::try_from(m.int("width")?).ok()?,
                u32::try_from(m.int("height")?).ok()?,
            ))
        });
        from_cfg
            .filter(|s| s.0 > 0 && s.1 > 0)
            .unwrap_or((800, 600))
    });
    let config = Config {
        width: size.0,
        height: size.1,
        font: {
            // The given or system Japanese face first, then Chinese
            // fallbacks as the player has them.
            let mut v: Vec<Vec<u8>> = match font {
                Some(f) => vec![fs::read(f)?],
                None => system_font().into_iter().collect(),
            };
            for p in [
                "C:\\Windows\\Fonts\\simsun.ttc",
                "C:\\Windows\\Fonts\\msyh.ttc",
                "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
                "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
            ] {
                if let Ok(d) = fs::read(p) {
                    v.push(d);
                }
            }
            v.into_iter()
                .map(|data| bsxx_runtime::windows::text::FontFile { data, index: 0 })
                .collect()
        },
        ..Config::default()
    };
    let mut s = Session::new(vm, Box::new(GameAssets::new(game)), config);
    s.trace = trace.is_some();
    if let Some(index) = index {
        s.set_sound(bsxx_audio::Sound::new(Box::new(index), 44100));
        s.capture_audio(true);
    }
    if let Some(f) = load {
        let file = Path::new(f);
        let common = file.with_file_name("common.dat");
        if common.is_file() {
            let data = fs::read(&common)?;
            let c = save::CommonSave::read(&data, &save::CommonLayout::guess(&data)?)?;
            s.load_common(&c)?;
        }
        let data = fs::read(file)?;
        let slot = save::SlotSave::read(&data, &save::SlotLayout::guess(&data)?)?;
        s.load_slot(&slot)?;
        out!("loaded {f}: {} layers", s.visible_layers());
    }
    if let Some(d) = saves {
        let dir = Path::new(d);
        s.options.save_dir = Some(dir.to_path_buf());
        // The common file holds the sort mode and the last slot.
        if let Ok(data) = fs::read(dir.join("common.dat")) {
            match save::CommonLayout::guess(&data)
                .and_then(|l| save::CommonSave::read(&data, &l))
                .map_err(|e| e.to_string())
                .and_then(|c| s.load_common(&c).map_err(|e| e.to_string()))
            {
                Ok(()) => out!("loaded {d}/common.dat"),
                Err(e) => out!("{d}/common.dat not used: {e}"),
            }
        }
    }
    if let Some(name) = open {
        if !s.open_named(&format!("open {name}")) {
            return Err(format!("no screen named {name}").into());
        }
    }
    // The pointer inputs: with `--until map` they wait for the map phase.
    let pointer = |s: &mut Session, clicks: &[(i32, i32)], mouse: Option<(i32, i32)>| {
        use bsxx_runtime::screens::Input;
        for &(x, y) in clicks {
            s.input(Input::Move(x, y));
            s.input(Input::Down(x, y));
            s.input(Input::Up(x, y));
        }
        if let Some((x, y)) = mouse {
            s.input(Input::Move(x, y));
        }
    };
    if !until_map {
        pointer(&mut s, &screen_clicks, mouse);
    }
    let shown = |s: &mut Session| -> Res {
        for e in s.take_events() {
            out!("{}", event_line(&e));
        }
        Ok(())
    };
    // With --title the loop goes on past --clicks until the button is pressed
    // (the title only opens after the first phase runs).
    let mut round = 0u32;
    // `--until map` first runs on, clicking, until the map phase waits.
    let mut to_map = until_map;
    let mut map_rounds = 0u32;
    loop {
        if to_map {
            map_rounds += 1;
            if map_rounds > MAP_ROUNDS {
                return Err("the map phase was not reached".into());
            }
        } else if !snap_wants_round(
            round,
            clicks,
            title_button.is_some() || museum_button.is_some(),
        ) {
            break;
        } else {
            round += 1;
        }
        let stop = s.run_until_blocked(SNAP_PHASE_MS)?;
        shown(&mut s)?;
        match stop {
            // A screen gets Down and Up in the middle of the screen.
            Stop::Screen
                if title_button.is_some()
                    && s.screen_names().last().is_some_and(|n| n == "title") =>
            {
                // Press the title button once, when the title is open.
                let i = title_button.take().unwrap_or(0);
                let at = s.screen_buttons().get(i).copied();
                let Some((x, y)) = at.filter(|p| p.0 >= 0) else {
                    return Err(format!("the title has no button {i}").into());
                };
                s.input(bsxx_runtime::screens::Input::Move(x, y));
                s.input(bsxx_runtime::screens::Input::Down(x, y));
                s.input(bsxx_runtime::screens::Input::Up(x, y));
            }
            // The same for the museum: button k is a mode (0 BGM to 4 bu).
            Stop::Screen
                if museum_button.is_some()
                    && s.screen_names().last().is_some_and(|n| n == "museum") =>
            {
                let i = museum_button.take().unwrap_or(0);
                let at = s.screen_buttons().get(i).copied();
                let Some((x, y)) = at.filter(|p| p.0 >= 0) else {
                    return Err(format!("the museum has no button {i}").into());
                };
                s.input(bsxx_runtime::screens::Input::Move(x, y));
                s.input(bsxx_runtime::screens::Input::Down(x, y));
                s.input(bsxx_runtime::screens::Input::Up(x, y));
                // Then the clicks inside the museum, in order, and the
                // pointer's last place.
                for (x, y) in std::mem::take(&mut museum_clicks) {
                    s.input(bsxx_runtime::screens::Input::Move(x, y));
                    s.input(bsxx_runtime::screens::Input::Down(x, y));
                    s.input(bsxx_runtime::screens::Input::Up(x, y));
                }
                if let Some((x, y)) = museum_mouse.take() {
                    s.input(bsxx_runtime::screens::Input::Move(x, y));
                }
            }
            Stop::Message | Stop::Forever | Stop::Screen => {
                s.click();
            }
            Stop::Select => {
                if let Some(k) = s.choice_keys().first().copied() {
                    s.choose(k);
                }
            }
            Stop::Map if to_map => {
                to_map = false;
                pointer(&mut s, &screen_clicks, mouse);
            }
            Stop::Map if !later_picks.is_empty() => {
                let p = later_picks.pop_front().into_iter().collect::<Vec<_>>();
                pointer(&mut s, &p, None);
            }
            Stop::Map | Stop::Quit | Stop::Time => break,
        }
    }
    if wheel != 0 {
        use bsxx_runtime::screens::Input;
        // Run on to the next wait, then turn the wheel.
        s.run_until_blocked(SNAP_PHASE_MS)?;
        shown(&mut s)?;
        for _ in 0..wheel.unsigned_abs() {
            s.input(Input::Wheel(wheel.signum()));
        }
    }
    // The steps of `--then`, in order, once the run has stopped at its last
    // wait.
    if !then.is_empty() {
        s.run_until_blocked(SNAP_PHASE_MS)?;
        shown(&mut s)?;
    }
    for step in &then {
        snap_step(&mut s, step)?;
        shown(&mut s)?;
    }
    s.advance(ms)?;
    shown(&mut s)?;
    if no_windows {
        s.windows = [false; 4];
    }
    fs::write(out, s.snapshot().to_png())?;
    if let Some(f) = wav {
        let pcm: Vec<u8> = s
            .take_audio()
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        write_wav(Path::new(f), 44100, &pcm)?;
        out!(
            "wrote {f}: {:.2} s of audio",
            pcm.len() as f64 / (44100.0 * 4.0)
        );
    }
    if let Some(f) = trace {
        let t = Trace {
            producer: Producer {
                kind: "runtime".into(),
                name: "bsxx-tool snap".into(),
                version: env!("CARGO_PKG_VERSION").into(),
            },
            game: None,
            notes: vec![format!("snap --clicks {clicks} --ms {ms}")],
            calls: s.take_trace(),
        };
        fs::write(f, t.to_json())?;
    }
    out!("wrote {out} at {} ms", s.now_ms);
    Ok(())
}

/// One step of `snap --then`: a key (`f6`, `f7`, `tab`), `right` (the right
/// button), `click` (a click for the script), `open:NAME`, `movie:NAME`
/// (`op` or `staffroll`, as the script command), `move:X,Y` or `click:X,Y`.
fn snap_step(s: &mut bsxx_runtime::session::Session, step: &str) -> Res {
    use bsxx_runtime::screens::{Input, KeyCode};
    let point = |v: &str| -> Result<(i32, i32), Box<dyn std::error::Error>> {
        let (x, y) = v
            .split_once(',')
            .ok_or("--then move: and click: take X,Y")?;
        Ok((x.trim().parse()?, y.trim().parse()?))
    };
    match step.split_once(':') {
        None => match step {
            "f6" => s.input(Input::Key(KeyCode::Other(0x75))),
            "f7" => s.input(Input::Key(KeyCode::Other(0x76))),
            "tab" => s.input(Input::Key(KeyCode::Tab)),
            "right" => s.input(Input::RightDown(0, 0)),
            "click" => {
                s.click();
            }
            _ => return Err(format!("--then {step}: unknown step").into()),
        },
        Some(("open", name)) => {
            if !s.open_named(&format!("open {name}")) {
                return Err(format!("no screen named {name}").into());
            }
        }
        Some(("movie", name)) => s.play_movie(name),
        Some(("move", p)) => {
            let (x, y) = point(p)?;
            s.input(Input::Move(x, y));
        }
        Some(("click", p)) => {
            let (x, y) = point(p)?;
            s.input(Input::Move(x, y));
            s.input(Input::Down(x, y));
            s.input(Input::Up(x, y));
        }
        Some(_) => return Err(format!("--then {step}: unknown step").into()),
    }
    Ok(())
}

#[cfg(test)]
mod snap_tests {
    use super::*;

    #[test]
    fn title_press_runs_without_clicks() {
        assert!(!snap_wants_round(0, 0, false));
        assert!(snap_wants_round(0, 0, true));
        assert!(!snap_wants_round(TITLE_ROUNDS, 0, true));
        assert!(snap_wants_round(3, 5, false));
        assert!(!snap_wants_round(5, 5, false));
    }
}
