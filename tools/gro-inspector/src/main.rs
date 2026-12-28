//! gro-inspector — M0 forensics for the Carnivores: Cityscape revival plan.
//!
//! Serious Engine 1 `.gro` archives are standard PKZIP files. This tool opens
//! `.gro`/`.zip` archives (recursing into nested `.gro` entries up to MAX_DEPTH),
//! verifies per-entry CRC32 via full decompression read, and also inspects loose
//! `.wld`, `.mdl`, `.tex`, `.ecl`, `.ini` files (or directories containing them).
//!
//! For each interesting non-archive entry, it records:
//!   - `prefix`: leading ASCII graphic/space bytes (up to 32 bytes), right-trimmed
//!   - `head_hex`: first 16 bytes as lowercase hex (for binary version tags)
//!
//! It also tallies ALL file extensions seen in the input, outputs a per-extension
//! chunk-prefix histogram, and supports `--baseline-gro` drift comparison.
//!
//! Clean-side tool: written from format observations and public specs only; no
//! GPL-derived code. See docs/Cityscape-Revival-TECH-DESIGN.md §5.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Cursor, Read, Seek};
use std::path::Path;
use zip::ZipArchive;

const INTERESTING_EXT: [&str; 6] = ["wld", "mdl", "tex", "ecl", "ini", "gro"];
const LOOSE_EXT: [&str; 5] = ["wld", "mdl", "tex", "ecl", "ini"];
const MAX_DEPTH: usize = 3;
const DUMP_CAP: usize = 40;
const HEAD_HEX_LEN: usize = 16;

#[derive(Clone)]
struct Entry {
    path: String,
    name: String,
    size: u64,
    crc_ok: bool,
    data: Vec<u8>,
}

type Hist = BTreeMap<String, BTreeMap<String, usize>>;
type ExtCounts = BTreeMap<String, usize>;

fn ext_of(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    match base.rfind('.') {
        Some(pos) => base[pos + 1..].to_ascii_lowercase(),
        None => String::new(),
    }
}

/// Leading chunk-ID string (e.g. "TVER", "BWorld 017"), capped at 32 bytes.
/// Spaces are part of chunk IDs — only NUL/non-printables end it.
fn printable_prefix(data: &[u8]) -> String {
    let mut s = String::new();
    for &b in data.iter().take(32) {
        if !(b.is_ascii_graphic() || b == b' ') {
            break;
        }
        s.push(b as char);
    }
    let trimmed = s.trim_end().to_string();
    if trimmed.is_empty() {
        "(binary)".to_string()
    } else {
        trimmed
    }
}

fn head_hex(data: &[u8]) -> String {
    data.iter()
        .take(HEAD_HEX_LEN)
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn hexdump(data: &[u8], n: usize) -> String {
    let n = n.min(data.len());
    let mut lines = Vec::new();
    let mut i = 0;
    while i < n {
        let end = (i + 16).min(n);
        let hex: String = data[i..end].iter().map(|b| format!("{b:02x} ")).collect();
        let asc: String = data[i..end]
            .iter()
            .map(|&b| if b.is_ascii_graphic() { b as char } else { '.' })
            .collect();
        lines.push(format!("  {i:06x}  {hex:<48} {asc}"));
        i = end;
    }
    lines.join("\n")
}

fn inspect_zip_reader<R: Read + Seek>(
    reader: R,
    depth: usize,
    prefix_path: &str,
    out: &mut Vec<Entry>,
    errors: &mut Vec<String>,
) {
    let mut archive = match ZipArchive::new(reader) {
        Ok(a) => a,
        Err(e) => {
            errors.push(format!("{prefix_path}: failed to open as PKZIP: {e}"));
            return;
        }
    };

    for i in 0..archive.len() {
        let mut file = match archive.by_index(i) {
            Ok(f) => f,
            Err(e) => {
                errors.push(format!(
                    "{prefix_path}#{i}: failed to read entry header: {e}"
                ));
                continue;
            }
        };
        if file.is_dir() {
            continue;
        }
        let name = file.name().replace('\\', "/");
        let declared_size = file.size();
        let mut buf = Vec::new();
        let crc_ok = match file.read_to_end(&mut buf) {
            Ok(_) => true,
            Err(e) => {
                errors.push(format!("{prefix_path}{name}: read/CRC error: {e}"));
                false
            }
        };
        let ext = ext_of(&name);
        let actual_size = if crc_ok {
            buf.len() as u64
        } else {
            declared_size
        };

        out.push(Entry {
            path: prefix_path.to_string(),
            name: name.clone(),
            size: actual_size,
            crc_ok,
            data: buf.clone(),
        });

        if ext == "gro" && depth < MAX_DEPTH && crc_ok {
            let nested_path = format!("{prefix_path}{name}/");
            inspect_zip_reader(Cursor::new(buf), depth + 1, &nested_path, out, errors);
        }
    }
}

fn inspect_dir(dir: &Path, root: &Path, out: &mut Vec<Entry>, errors: &mut Vec<String>) {
    let rd = match fs::read_dir(dir) {
        Ok(r) => r,
        Err(e) => {
            errors.push(format!("{}: cannot read dir: {e}", dir.display()));
            return;
        }
    };
    let mut paths: Vec<_> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
    paths.sort();

    for p in paths {
        if p.is_dir() {
            inspect_dir(&p, root, out, errors);
            continue;
        }
        let ext = p
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if !LOOSE_EXT.contains(&ext.as_str()) {
            continue;
        }
        let rel = p.strip_prefix(root).unwrap_or(&p);
        let name = rel.to_string_lossy().replace('\\', "/");
        match fs::read(&p) {
            Ok(data) => {
                let size = data.len() as u64;
                out.push(Entry {
                    path: String::new(),
                    name,
                    size,
                    crc_ok: true,
                    data,
                });
            }
            Err(e) => errors.push(format!("{}: read error: {e}", p.display())),
        }
    }
}

fn inspect_input(input: &str, out: &mut Vec<Entry>, errors: &mut Vec<String>) {
    let p = Path::new(input);
    if p.is_dir() {
        inspect_dir(p, p, out, errors);
        return;
    }
    let ext = ext_of(input);
    if ext == "gro" || ext == "zip" {
        match File::open(p) {
            Ok(f) => inspect_zip_reader(f, 0, "", out, errors),
            Err(e) => errors.push(format!("{input}: cannot open: {e}")),
        }
        return;
    }
    if LOOSE_EXT.contains(&ext.as_str()) {
        let name = p
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(input)
            .to_string();
        match fs::read(p) {
            Ok(data) => {
                let size = data.len() as u64;
                out.push(Entry {
                    path: String::new(),
                    name,
                    size,
                    crc_ok: true,
                    data,
                });
            }
            Err(e) => errors.push(format!("{input}: read error: {e}")),
        }
        return;
    }
    errors.push(format!("{input}: unsupported input type (expected .gro, .zip, directory, or loose .wld/.mdl/.tex/.ecl/.ini)"));
}

fn extension_counts(entries: &[Entry]) -> ExtCounts {
    let mut counts = ExtCounts::new();
    for e in entries {
        let ext = ext_of(&e.name);
        let key = if ext.is_empty() {
            "(none)".to_string()
        } else {
            ext
        };
        *counts.entry(key).or_insert(0) += 1;
    }
    counts
}

fn histogram(entries: &[Entry]) -> Hist {
    let mut h = Hist::new();
    for e in entries {
        let ext = ext_of(&e.name);
        if ext == "gro" || !INTERESTING_EXT.contains(&ext.as_str()) {
            continue;
        }
        let key = printable_prefix(&e.data);
        *h.entry(ext).or_default().entry(key).or_insert(0) += 1;
    }
    h
}

fn print_extensions(counts: &ExtCounts) {
    println!("── all extensions ──");
    for (ext, n) in counts {
        println!("  .{ext:<12} × {n}");
    }
}

fn print_hist(title: &str, h: &Hist) {
    println!("── {title} ──");
    for (ext, prefixes) in h {
        println!("  .{ext}: {} files", prefixes.values().sum::<usize>());
        for (pfx, n) in prefixes {
            println!("    {pfx:<24} × {n}");
        }
    }
}

fn print_delta(h_city: &Hist, h_base: &Hist) {
    println!("── chunk drift: Cityscape vs baseline ──");
    let mut exts: Vec<String> = h_city.keys().chain(h_base.keys()).cloned().collect();
    exts.sort();
    exts.dedup();
    for ext in exts {
        let empty = BTreeMap::new();
        let c = h_city.get(&ext).unwrap_or(&empty);
        let b = h_base.get(&ext).unwrap_or(&empty);
        let mut pfx: Vec<&String> = c.keys().chain(b.keys()).collect();
        pfx.sort();
        pfx.dedup();
        println!("  .{ext}");
        for p in pfx {
            let nc = c.get(p).copied().unwrap_or(0);
            let nb = b.get(p).copied().unwrap_or(0);
            let flag = match (nc > 0, nb > 0) {
                (true, false) => "  ← Cityscape-only",
                (false, true) => "  ← baseline-only (drift!)",
                _ => "",
            };
            println!("    {p:<24} city ×{nc:<4} base ×{nb:<4}{flag}");
        }
    }
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn hist_json(h: &Hist) -> String {
    let exts: Vec<String> = h
        .iter()
        .map(|(e, ps)| {
            let inner: Vec<String> = ps
                .iter()
                .map(|(p, n)| format!("\"{}\":{}", json_escape(p), n))
                .collect();
            format!("\"{}\":{{{}}}", json_escape(e), inner.join(","))
        })
        .collect();
    format!("{{{}}}", exts.join(","))
}

fn exts_json(counts: &ExtCounts) -> String {
    let inner: Vec<String> = counts
        .iter()
        .map(|(e, n)| format!("\"{}\":{}", json_escape(e), n))
        .collect();
    format!("{{{}}}", inner.join(","))
}

fn write_json(
    path: &str,
    entries: &[Entry],
    hist: &Hist,
    counts: &ExtCounts,
) -> std::io::Result<()> {
    let rows: Vec<String> = entries
        .iter()
        .map(|e| {
            format!(
                "{{\"path\":\"{}\",\"name\":\"{}\",\"size\":{},\"crc_ok\":{},\"prefix\":\"{}\",\"head_hex\":\"{}\"}}",
                json_escape(&e.path),
                json_escape(&e.name),
                e.size,
                e.crc_ok,
                json_escape(&printable_prefix(&e.data)),
                head_hex(&e.data),
            )
        })
        .collect();
    let doc = format!(
        "{{\"entries\":[{}],\"histogram\":{},\"extensions\":{}}}",
        rows.join(","),
        hist_json(hist),
        exts_json(counts),
    );
    fs::write(path, doc)
}

fn main() {
    let mut it = std::env::args().skip(1);
    let mut inputs: Vec<String> = Vec::new();
    let mut baseline: Option<String> = None;
    let mut json_out: Option<String> = None;
    let mut hex_n: usize = 48;
    let mut dump_all = false;
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--baseline-gro" => baseline = it.next(),
            "--json" => json_out = it.next(),
            "--hex" => {
                hex_n = it
                    .next()
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(48)
            }
            "--all" => dump_all = true,
            other => inputs.push(other.to_string()),
        }
    }
    if inputs.is_empty() {
        eprintln!(
            "usage: gro-inspector <input>... [--baseline-gro SS1.gro] [--json out.json] [--hex 48] [--all]"
        );
        std::process::exit(2);
    }

    println!("gro-inspector — Cityscape M0 forensics (PKZIP .gro + loose assets)");
    let mut entries = Vec::new();
    let mut errors = Vec::new();
    for inp in &inputs {
        inspect_input(inp, &mut entries, &mut errors);
    }
    entries.sort_by(|a, b| a.path.cmp(&b.path).then_with(|| a.name.cmp(&b.name)));

    let crc_ok = entries.iter().filter(|e| e.crc_ok).count();
    println!(
        "entries: {} parsed; CRC/read ok on {crc_ok}/{}",
        entries.len(),
        entries.len()
    );
    for err in &errors {
        println!("  ! {err}");
    }

    let counts = extension_counts(&entries);
    print_extensions(&counts);

    let mut dumped = 0usize;
    for e in &entries {
        let ext = ext_of(&e.name);
        if ext == "gro" || !INTERESTING_EXT.contains(&ext.as_str()) {
            continue;
        }
        if !dump_all && dumped >= DUMP_CAP {
            println!("\n(more entries omitted — use --all)");
            break;
        }
        let pfx = printable_prefix(&e.data);
        println!(
            "\n{}{} — {} bytes, crc {}",
            e.path,
            e.name,
            e.size,
            if e.crc_ok { "ok" } else { "MISMATCH" }
        );
        println!(
            "  chunk-id prefix: {pfx:?}  head_hex: {}",
            head_hex(&e.data)
        );
        println!("{}", hexdump(&e.data, hex_n));
        dumped += 1;
    }

    let hist_city = histogram(&entries);
    print_hist(
        "Cityscape chunk-prefix histogram (per extension)",
        &hist_city,
    );

    if let Some(bp) = &baseline {
        let mut bentries = Vec::new();
        let mut berrors = Vec::new();
        inspect_input(bp, &mut bentries, &mut berrors);
        for err in &berrors {
            eprintln!("baseline error: {err}");
        }
        let hist_base = histogram(&bentries);
        print_delta(&hist_city, &hist_base);
    }

    if let Some(jp) = &json_out {
        if let Err(e) = write_json(jp, &entries, &hist_city, &counts) {
            eprintln!("cannot write {jp}: {e}");
        } else {
            println!("\njson report written to {jp}");
        }
    }

    if !errors.is_empty() || crc_ok < entries.len() {
        std::process::exit(5);
    }
}
