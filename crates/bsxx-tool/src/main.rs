//! `bsxx-tool`: inspect and extract BSXX game files.

use bsxx_format::{bsa, bsg, script};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "\
usage: bsxx-tool <command> ...
  ls <archive>                       list the files in a BSAr archive
  extract <archive> <dir> [filter]   extract files (path contains filter)
  png <file> <dir>                   decode a BSS-Graphics file or composition to PNG
  script <file>                      header and tables of a BSXScript file
  text <file>                        messages in code order
  dis <file>                         list the instructions
  check <dir>                        open every archive under dir and decode
                                     every image and script in them";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let res = match a.as_slice() {
        ["ls", arc] => ls(Path::new(arc)),
        ["extract", arc, dir] => extract(Path::new(arc), Path::new(dir), ""),
        ["extract", arc, dir, filter] => extract(Path::new(arc), Path::new(dir), filter),
        ["png", file, dir] => png(Path::new(file), Path::new(dir)),
        ["script", file] => script_info(Path::new(file)),
        ["text", file] => text(Path::new(file)),
        ["dis", file] => dis(Path::new(file)),
        ["check", dir] => check(Path::new(dir)),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

type Res = Result<(), Box<dyn std::error::Error>>;

fn ls(arc: &Path) -> Res {
    let a = bsa::Archive::open(arc)?;
    println!("version {}, {} files", a.index.version, a.entries().len());
    for e in a.entries() {
        println!("{:>10x} {:>10} {}", e.offset, e.size, e.path);
    }
    Ok(())
}

fn extract(arc: &Path, dir: &Path, filter: &str) -> Res {
    let mut a = bsa::Archive::open(arc)?;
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
    println!("extracted {} files", entries.len());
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
    let data = fs::read(file)?;
    fs::create_dir_all(dir)?;
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    for (i, at) in bsg::frames(&data)?.into_iter().enumerate() {
        let img = bsg::decode_at(&data, at)?;
        let out = dir.join(format!("{stem}#{i:03}.png"));
        write_png(&out, &img)?;
        println!(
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
    Ok(script::Script::parse(fs::read(file)?)?)
}

fn script_info(file: &Path) -> Res {
    let s = load_script(file)?;
    println!("BSXScript 3.{}", s.minor);
    print!("header 0x10..0x38:");
    for at in (0x10..0x38).step_by(4) {
        print!(" {:x}", s.header_field(at).unwrap_or(0));
    }
    println!();
    println!("code at {:#x}, {} bytes", s.code_offset, s.code_size);
    for (n, t) in s.tables.iter().enumerate() {
        println!(
            "table {n}: list {:#x} ({} bytes), block {:#x}, extra {:#x}",
            t.list_offset, t.list_size, t.block_offset, t.extra
        );
        if n > 0 {
            for i in 0..s.string_count(n).min(3) {
                println!(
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
    print!("opcodes:");
    for (op, n) in &counts {
        print!(" {op:02x}x{n}");
    }
    println!();
    if let Some(e) = bad {
        println!("stopped: {e}");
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
            println!("{}{}", name, s.message(msg as usize)?);
        }
    }
    Ok(())
}

fn dis(file: &Path) -> Res {
    let s = load_script(file)?;
    for ins in s.instructions() {
        let ins = ins?;
        print!("{:08x}  {:02x}", ins.offset, ins.opcode);
        for b in ins.operands {
            print!(" {b:02x}");
        }
        println!();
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
    other: BTreeMap<String, usize>,
    errors: Vec<String>,
}

fn check(dir: &Path) -> Res {
    let mut t = Tally::default();
    let mut files = Vec::new();
    walk(dir, &mut files)?;
    for path in files {
        let mut head = [0u8; 16];
        let ok = fs::File::open(&path)
            .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut head))
            .is_ok();
        if !ok {
            continue;
        }
        let name = path.display().to_string();
        if head.starts_with(b"BSAr") {
            match bsa::Archive::open(&path) {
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
            check_data(&mut t, &name, &fs::read(&path)?);
        }
    }
    println!(
        "{} archives {:?}, {} files in them or loose, {} images, {} scripts {:?}",
        t.archives, t.archive_versions, t.files, t.images, t.scripts, t.script_versions
    );
    println!("other kinds: {:?}", t.other);
    println!("{} errors", t.errors.len());
    for e in t.errors.iter().take(50) {
        println!("  {e}");
    }
    Ok(())
}

fn check_data(t: &mut Tally, name: &str, data: &[u8]) {
    t.files += 1;
    if bsg::is_bsg(data) {
        t.images += 1;
        let res = bsg::frames(data).and_then(|fr| {
            fr.into_iter()
                .try_for_each(|at| bsg::decode_at(data, at).map(|_| ()))
        });
        if let Err(e) = res {
            t.errors.push(format!("{name}: {e}"));
        }
    } else if let Some(minor) = script::minor_version(data) {
        t.scripts += 1;
        *t.script_versions.entry(minor).or_default() += 1;
        let res = script::Script::parse(data.to_vec()).and_then(|s| {
            for ins in s.instructions() {
                if let Some((_, m, n)) = ins?.message() {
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

fn walk(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for e in fs::read_dir(dir)? {
        let p = e?.path();
        if p.is_dir() {
            walk(&p, out)?;
        } else {
            out.push(p);
        }
    }
    Ok(())
}
