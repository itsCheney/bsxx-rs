//! `bsxx-tool`: inspect and extract BSXX game files.

use bsxx_audio::{Class, GameSounds, Group, Mixer, SoundFiles};
use bsxx_format::game::{self, GameFile, GameFiles};
use bsxx_format::{bsa, bsg, script};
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
  snap <dir|iso> [options] [--font file] [--wav out.wav] -o out.png
                                     run the game headless and write the screen as
                                     a PNG. Options: --clicks N (messages and
                                     waits to click through, 0) --ms T (more
                                     milliseconds to run at the end, 0) --size WxH
                                     (from bsxx.cfg, else 800x600) --trace FILE; --font FILE is the
                                     font that draws the message text (a system
                                     Japanese font is looked for otherwise)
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
    out!("BSXScript 3.{}", s.minor);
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
    script_versions: BTreeMap<u8, usize>,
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
        } else if bsg::is_bsg(&head) || script::minor_version(&head).is_some() {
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
    } else if let Some(minor) = script::minor_version(data) {
        t.scripts += 1;
        *t.script_versions.entry(minor).or_default() += 1;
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
    let mut wav = None;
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
        font: match font {
            Some(f) => Some(fs::read(f)?),
            None => system_font(),
        },
        ..Config::default()
    };
    let mut s = Session::new(vm, Box::new(GameAssets::new(game)), config);
    s.trace = trace.is_some();
    if let Some(index) = index {
        s.set_sound(bsxx_audio::Sound::new(Box::new(index), 44100));
        s.capture_audio(true);
    }
    let shown = |s: &mut Session| -> Res {
        for e in s.take_events() {
            out!("{}", event_line(&e));
        }
        Ok(())
    };
    for _ in 0..clicks {
        let stop = s.run_until_blocked(SNAP_PHASE_MS)?;
        shown(&mut s)?;
        match stop {
            Stop::Message | Stop::Forever => {
                s.click();
            }
            Stop::Select => {
                if let Some(k) = s.choice_keys().first().copied() {
                    s.choose(k);
                }
            }
            Stop::Quit | Stop::Time => break,
        }
    }
    s.advance(ms)?;
    shown(&mut s)?;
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
