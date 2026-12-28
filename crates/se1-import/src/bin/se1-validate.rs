use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use se1_import::mdl::MdlFile;
use se1_import::tex::TexFile;
use se1_import::wld::WldFile;

#[derive(Default)]
struct VersionStats {
    total: usize,
    passed: usize,
    failed: usize,
}

#[derive(Default)]
struct Report {
    tex_by_source_ver: BTreeMap<(String, String), VersionStats>,
    mdl_by_source_ver: BTreeMap<(String, String), VersionStats>,
    tex_opaque: usize,
    tex_alpha: usize,
    tex_effect: usize,
    tex_prefer_32: usize,
    tex_sentinel: usize,
    tex_legacy_fxbf: usize,
    tex_fxb2: usize,
    mdl_vtx_formats: BTreeMap<String, usize>,
    mdl_stmk_count: usize,
    mdl_coli_count: usize,
    mdl_mdpl_polys: usize,
    mdl_mdp2_polys: usize,
    mdl_txv2_mips: usize,
    mdl_txv_other_mips: usize,
    wld_rows: Vec<WldRow>,
    wld_entity_classes: BTreeMap<String, usize>,
    wld_prop_ids: BTreeMap<u32, BTreeMap<u8, usize>>,
    wld_total: usize,
    wld_passed: usize,
    wld_failed: usize,
    failures: Vec<Failure>,
}

struct WldRow {
    source: String,
    name: String,
    size: usize,
    brushes: usize,
    mips: usize,
    sectors: usize,
    polygons: usize,
    portals: usize,
    entities: usize,
    status: String,
}

struct Failure {
    source: String,
    name: String,
    format: String,
    version: String,
    offset: usize,
    message: String,
}

struct Args {
    gro: Option<PathBuf>,
    loose_dir: Option<PathBuf>,
    dump_dir: Option<PathBuf>,
    wld_dump_dir: Option<PathBuf>,
}

fn parse_args() -> Result<Args, String> {
    let mut gro = None;
    let mut loose_dir = None;
    let mut dump_dir = None;
    let mut wld_dump_dir = None;
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--gro" => {
                gro = Some(PathBuf::from(
                    it.next().ok_or("--gro requires a path argument")?,
                ));
            }
            "--loose-dir" => {
                loose_dir = Some(PathBuf::from(
                    it.next().ok_or("--loose-dir requires a path argument")?,
                ));
            }
            "--dump-dir" => {
                dump_dir = Some(PathBuf::from(
                    it.next().ok_or("--dump-dir requires a path argument")?,
                ));
            }
            "--wld-dump-dir" => {
                wld_dump_dir = Some(PathBuf::from(
                    it.next().ok_or("--wld-dump-dir requires a path argument")?,
                ));
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    if gro.is_none() && loose_dir.is_none() {
        return Err(
            "usage: se1-validate [--gro <path>] [--loose-dir <path>] [--dump-dir <path>] [--wld-dump-dir <path>]"
                .into(),
        );
    }
    Ok(Args {
        gro,
        loose_dir,
        dump_dir,
        wld_dump_dir,
    })
}

fn ext_lower(name: &str) -> Option<String> {
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
}

fn sanitize_filename(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' {
            out.push(c);
        } else {
            out.push('_');
        }
    }
    out
}

fn write_png(path: &Path, w: u32, h: u32, rgba: &[u8]) -> Result<(), String> {
    let file = File::create(path).map_err(|e| format!("create {}: {e}", path.display()))?;
    let mut encoder = png::Encoder::new(file, w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|e| format!("png header {}: {e}", path.display()))?;
    writer
        .write_image_data(rgba)
        .map_err(|e| format!("png write {}: {e}", path.display()))?;
    Ok(())
}

fn collect_loose_files(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("read_dir {}: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("dir entry error: {e}"))?;
        let path = entry.path();
        if path.is_dir() {
            collect_loose_files(&path, out)?;
        } else if path.is_file() {
            if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                let lower = ext.to_ascii_lowercase();
                if lower == "tex" || lower == "mdl" || lower == "wld" {
                    out.push(path);
                }
            }
        }
    }
    Ok(())
}

fn peek_tex_version(data: &[u8]) -> String {
    if data.len() >= 8 && &data[0..4] == b"TVER" {
        let v = i32::from_le_bytes([data[4], data[5], data[6], data[7]]);
        format!("v{v}")
    } else {
        "unknown".into()
    }
}

fn peek_mdl_version(data: &[u8]) -> String {
    if data.len() >= 8 && &data[0..4] == b"MDAT" {
        String::from_utf8_lossy(&data[4..8]).into_owned()
    } else {
        "unknown".into()
    }
}

fn process_tex(
    source: &str,
    name: &str,
    data: &[u8],
    report: &mut Report,
    dump_dir: Option<&Path>,
    dumped_tex: &mut BTreeSet<String>,
) {
    let ver_guess = peek_tex_version(data);
    match TexFile::parse(data) {
        Ok(tex) => {
            let ver = format!("v{}", tex.version);
            let stats = report
                .tex_by_source_ver
                .entry((source.to_string(), ver.clone()))
                .or_default();
            stats.total += 1;

            if tex.stopped_by_sentinel {
                report.tex_sentinel += 1;
            }
            if tex.has_legacy_fxbf {
                report.tex_legacy_fxbf += 1;
            }
            if tex.effect_buffers.is_some() {
                report.tex_fxb2 += 1;
            }

            let is_alpha = tex.meta.as_ref().map(|m| m.has_alpha()).unwrap_or(false);
            if let Some(m) = &tex.meta {
                if (m.flags & se1_import::tex::TEX_FLAG_PREFER_32BIT) != 0 {
                    report.tex_prefer_32 += 1;
                }
            }
            if tex.is_effect() {
                report.tex_effect += 1;
            } else if is_alpha {
                report.tex_alpha += 1;
            } else {
                report.tex_opaque += 1;
            }

            match tex.decode_mip0_rgba(0) {
                Ok(maybe_img) => {
                    stats.passed += 1;
                    if let (Some(dir), Some((w, h, rgba))) = (dump_dir, maybe_img) {
                        let kind = if is_alpha { "alpha" } else { "opaque" };
                        let bucket = format!("{ver}_{kind}");
                        if !dumped_tex.contains(&bucket) && w >= 16 && h >= 16 {
                            let fname = format!("tex_{}_{}.png", bucket, sanitize_filename(name));
                            let out_path = dir.join(fname);
                            if let Err(e) = write_png(&out_path, w, h, &rgba) {
                                eprintln!("warning: {e}");
                            } else {
                                dumped_tex.insert(bucket);
                            }
                        }
                    }
                }
                Err(e) => {
                    stats.failed += 1;
                    report.failures.push(Failure {
                        source: source.to_string(),
                        name: name.to_string(),
                        format: "TEX".into(),
                        version: ver,
                        offset: e.offset,
                        message: format!("decode_mip0_rgba(0): {}", e.message),
                    });
                }
            }
        }
        Err(e) => {
            let stats = report
                .tex_by_source_ver
                .entry((source.to_string(), ver_guess.clone()))
                .or_default();
            stats.total += 1;
            stats.failed += 1;
            report.failures.push(Failure {
                source: source.to_string(),
                name: name.to_string(),
                format: "TEX".into(),
                version: ver_guess,
                offset: e.offset,
                message: e.message,
            });
        }
    }
}

fn process_mdl(
    source: &str,
    name: &str,
    data: &[u8],
    report: &mut Report,
    dump_dir: Option<&Path>,
    dumped_mdl: &mut BTreeSet<String>,
) {
    let ver_guess = peek_mdl_version(data);
    match MdlFile::parse(data) {
        Ok(mdl) => {
            let ver = mdl.version.as_str().to_string();
            let stats = report
                .mdl_by_source_ver
                .entry((source.to_string(), ver.clone()))
                .or_default();
            stats.total += 1;

            *report
                .mdl_vtx_formats
                .entry(mdl.vertex_format.as_str().to_string())
                .or_default() += 1;
            if mdl.patch_format_legacy_stmk {
                report.mdl_stmk_count += 1;
            }
            if mdl.collide_as_cube {
                report.mdl_coli_count += 1;
            }
            for mip in &mdl.mips {
                if &mip.tex_vertex_tag == b"TXV2" {
                    report.mdl_txv2_mips += 1;
                } else {
                    report.mdl_txv_other_mips += 1;
                }
                for p in &mip.polygons {
                    match p.format {
                        se1_import::mdl::PolygonFormat::Mdpl => report.mdl_mdpl_polys += 1,
                        se1_import::mdl::PolygonFormat::Mdp2 => report.mdl_mdp2_polys += 1,
                    }
                }
            }

            let res = if mdl.frame_count > 0 && !mdl.mips.is_empty() {
                mdl.frame_positions(0).and_then(|_| mdl.to_obj(0, 0))
            } else {
                Ok(String::new())
            };

            match res {
                Ok(obj) => {
                    stats.passed += 1;
                    if let Some(dir) = dump_dir {
                        if !obj.is_empty() && !dumped_mdl.contains(&ver) {
                            let fname = format!("mdl_{}_{}.obj", ver, sanitize_filename(name));
                            let out_path = dir.join(fname);
                            if let Err(e) = fs::write(&out_path, obj) {
                                eprintln!("warning: write {}: {e}", out_path.display());
                            } else {
                                dumped_mdl.insert(ver);
                            }
                        }
                    }
                }
                Err(e) => {
                    stats.failed += 1;
                    report.failures.push(Failure {
                        source: source.to_string(),
                        name: name.to_string(),
                        format: "MDL".into(),
                        version: ver,
                        offset: e.offset,
                        message: format!("validate/to_obj(0,0): {}", e.message),
                    });
                }
            }
        }
        Err(e) => {
            let stats = report
                .mdl_by_source_ver
                .entry((source.to_string(), ver_guess.clone()))
                .or_default();
            stats.total += 1;
            stats.failed += 1;
            report.failures.push(Failure {
                source: source.to_string(),
                name: name.to_string(),
                format: "MDL".into(),
                version: ver_guess,
                offset: e.offset,
                message: e.message,
            });
        }
    }
}

fn process_wld(
    source: &str,
    name: &str,
    data: &[u8],
    report: &mut Report,
    wld_dump_dir: Option<&Path>,
) {
    report.wld_total += 1;
    match WldFile::parse(data) {
        Ok(wld) => {
            report.wld_passed += 1;
            let st = wld.stats();
            for ent in &wld.entities {
                *report
                    .wld_entity_classes
                    .entry(ent.class_file.clone())
                    .or_default() += 1;
                for prop in &ent.properties {
                    *report
                        .wld_prop_ids
                        .entry(prop.id)
                        .or_default()
                        .entry(prop.prop_type)
                        .or_default() += 1;
                }
            }
            if let Some(dir) = wld_dump_dir {
                let base = Path::new(name)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(name);
                let out_name = if base.eq_ignore_ascii_case("_1_wilderness.wld") {
                    Some("_1_wilderness.obj")
                } else if base.eq_ignore_ascii_case("DM_01_CS.wld") {
                    Some("DM_01_CS.obj")
                } else {
                    None
                };
                if let Some(fname) = out_name {
                    let obj = wld.export_brushes_obj();
                    let out_path = dir.join(fname);
                    if let Err(e) = fs::write(&out_path, obj) {
                        eprintln!("warning: write {}: {e}", out_path.display());
                    }
                }
            }
            report.wld_rows.push(WldRow {
                source: source.to_string(),
                name: name.to_string(),
                size: data.len(),
                brushes: st.brushes,
                mips: st.mips,
                sectors: st.sectors,
                polygons: st.polygons,
                portals: st.portals,
                entities: st.entities,
                status: "OK (EOF)".into(),
            });
        }
        Err(e) => {
            report.wld_failed += 1;
            report.wld_rows.push(WldRow {
                source: source.to_string(),
                name: name.to_string(),
                size: data.len(),
                brushes: 0,
                mips: 0,
                sectors: 0,
                polygons: 0,
                portals: 0,
                entities: 0,
                status: "FAIL".into(),
            });
            report.failures.push(Failure {
                source: source.to_string(),
                name: name.to_string(),
                format: "WLD".into(),
                version: "b10000".into(),
                offset: e.offset,
                message: e.to_string(),
            });
        }
    }
}

fn print_report(report: &Report) {
    println!("=== SE1 Asset Validation Report ===");
    println!();
    println!("Textures (.tex):");
    println!(
        "{:<12} {:<10} {:>8} {:>8} {:>8}",
        "Source", "Version", "Total", "Passed", "Failed"
    );
    println!("{}", "-".repeat(50));
    let mut tex_total = 0;
    let mut tex_passed = 0;
    let mut tex_failed = 0;
    for ((src, ver), st) in &report.tex_by_source_ver {
        println!(
            "{:<12} {:<10} {:>8} {:>8} {:>8}",
            src, ver, st.total, st.passed, st.failed
        );
        tex_total += st.total;
        tex_passed += st.passed;
        tex_failed += st.failed;
    }
    println!(
        "{:<12} {:<10} {:>8} {:>8} {:>8}",
        "TOTAL", "all", tex_total, tex_passed, tex_failed
    );
    println!(
        "  Flags/Kinds: opaque={}, alpha={}, effect={}, prefer_32bit={}, sentinel={}, fxbf={}, fxb2={}",
        report.tex_opaque,
        report.tex_alpha,
        report.tex_effect,
        report.tex_prefer_32,
        report.tex_sentinel,
        report.tex_legacy_fxbf,
        report.tex_fxb2
    );
    println!();
    println!("Models (.mdl):");
    println!(
        "{:<12} {:<10} {:>8} {:>8} {:>8}",
        "Source", "Version", "Total", "Passed", "Failed"
    );
    println!("{}", "-".repeat(50));
    let mut mdl_total = 0;
    let mut mdl_passed = 0;
    let mut mdl_failed = 0;
    for ((src, ver), st) in &report.mdl_by_source_ver {
        println!(
            "{:<12} {:<10} {:>8} {:>8} {:>8}",
            src, ver, st.total, st.passed, st.failed
        );
        mdl_total += st.total;
        mdl_passed += st.passed;
        mdl_failed += st.failed;
    }
    println!(
        "{:<12} {:<10} {:>8} {:>8} {:>8}",
        "TOTAL", "all", mdl_total, mdl_passed, mdl_failed
    );
    println!("  Vertex formats: {:?}", report.mdl_vtx_formats);
    println!(
        "  Chunks: stmk={}, coli={}, mdpl_polys={}, mdp2_polys={}, txv2_mips={}, txv_other_mips={}",
        report.mdl_stmk_count,
        report.mdl_coli_count,
        report.mdl_mdpl_polys,
        report.mdl_mdp2_polys,
        report.mdl_txv2_mips,
        report.mdl_txv_other_mips
    );

    if report.wld_total > 0 {
        println!();
        println!(
            "Worlds (.wld): {} total, {} passed, {} failed",
            report.wld_total, report.wld_passed, report.wld_failed
        );
        println!(
            "{:<7} {:<32} {:>10} {:>7} {:>6} {:>7} {:>8} {:>7} {:>8}  Status",
            "Source", "File", "Bytes", "Brushes", "Mips", "Sectors", "Polys", "Portals", "Entities"
        );
        println!("{}", "-".repeat(112));
        for row in &report.wld_rows {
            println!(
                "{:<7} {:<32} {:>10} {:>7} {:>6} {:>7} {:>8} {:>7} {:>8}  {}",
                row.source,
                row.name,
                row.size,
                row.brushes,
                row.mips,
                row.sectors,
                row.polygons,
                row.portals,
                row.entities,
                row.status
            );
        }

        if !report.wld_entity_classes.is_empty() {
            println!();
            println!(
                "Unique Entity Classes ({}):",
                report.wld_entity_classes.len()
            );
            for (cls, count) in &report.wld_entity_classes {
                println!("  {:>6}  {}", count, cls);
            }
        }

        if !report.wld_prop_ids.is_empty() {
            println!();
            println!(
                "Unique Entity Property IDs ({}):",
                report.wld_prop_ids.len()
            );
            for (id, types) in &report.wld_prop_ids {
                let parts: Vec<String> = types.iter().map(|(t, c)| format!("t{t}:{c}")).collect();
                println!("  id={:<6} {}", id, parts.join(", "));
            }
        }
    }

    if !report.failures.is_empty() {
        println!();
        println!("Failures ({}):", report.failures.len());
        for f in &report.failures {
            println!(
                "  [{} {} {}] {} @ 0x{:X} ({}): {}",
                f.source, f.format, f.version, f.name, f.offset, f.offset, f.message
            );
        }
    }
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
    };

    if let Some(dir) = &args.dump_dir {
        if let Err(e) = fs::create_dir_all(dir) {
            eprintln!("error: create dump dir {}: {e}", dir.display());
            return ExitCode::FAILURE;
        }
    }
    if let Some(dir) = &args.wld_dump_dir {
        if let Err(e) = fs::create_dir_all(dir) {
            eprintln!("error: create wld dump dir {}: {e}", dir.display());
            return ExitCode::FAILURE;
        }
    }

    let mut report = Report::default();
    let mut dumped_tex = BTreeSet::new();
    let mut dumped_mdl = BTreeSet::new();

    if let Some(gro_path) = &args.gro {
        let file = match File::open(gro_path) {
            Ok(f) => f,
            Err(e) => {
                eprintln!("error: open {}: {e}", gro_path.display());
                return ExitCode::FAILURE;
            }
        };
        let mut archive = match zip::ZipArchive::new(file) {
            Ok(a) => a,
            Err(e) => {
                eprintln!("error: read zip {}: {e}", gro_path.display());
                return ExitCode::FAILURE;
            }
        };

        let mut buf = Vec::new();
        for i in 0..archive.len() {
            let mut entry = match archive.by_index(i) {
                Ok(e) => e,
                Err(e) => {
                    eprintln!("error: zip entry {i}: {e}");
                    return ExitCode::FAILURE;
                }
            };
            if entry.is_dir() {
                continue;
            }
            let name = entry.name().to_string();
            let Some(ext) = ext_lower(&name) else {
                continue;
            };
            if ext != "tex" && ext != "mdl" && ext != "wld" {
                continue;
            }
            buf.clear();
            if let Err(e) = entry.read_to_end(&mut buf) {
                eprintln!("error: read zip entry {name}: {e}");
                return ExitCode::FAILURE;
            }
            if ext == "tex" {
                process_tex(
                    "gro",
                    &name,
                    &buf,
                    &mut report,
                    args.dump_dir.as_deref(),
                    &mut dumped_tex,
                );
            } else if ext == "mdl" {
                process_mdl(
                    "gro",
                    &name,
                    &buf,
                    &mut report,
                    args.dump_dir.as_deref(),
                    &mut dumped_mdl,
                );
            } else {
                process_wld(
                    "gro",
                    &name,
                    &buf,
                    &mut report,
                    args.wld_dump_dir.as_deref(),
                );
            }
        }
    }

    if let Some(loose_dir) = &args.loose_dir {
        let mut files = Vec::new();
        if let Err(e) = collect_loose_files(loose_dir, &mut files) {
            eprintln!("error: {e}");
            return ExitCode::FAILURE;
        }
        files.sort();
        for path in files {
            let rel = path
                .strip_prefix(loose_dir)
                .unwrap_or(&path)
                .to_string_lossy()
                .to_string();
            let data = match fs::read(&path) {
                Ok(d) => d,
                Err(e) => {
                    eprintln!("error: read {}: {e}", path.display());
                    return ExitCode::FAILURE;
                }
            };
            match ext_lower(&rel).as_deref() {
                Some("tex") => process_tex(
                    "loose",
                    &rel,
                    &data,
                    &mut report,
                    args.dump_dir.as_deref(),
                    &mut dumped_tex,
                ),
                Some("mdl") => process_mdl(
                    "loose",
                    &rel,
                    &data,
                    &mut report,
                    args.dump_dir.as_deref(),
                    &mut dumped_mdl,
                ),
                Some("wld") => process_wld(
                    "loose",
                    &rel,
                    &data,
                    &mut report,
                    args.wld_dump_dir.as_deref(),
                ),
                _ => {}
            }
        }
    }

    print_report(&report);

    if report.failures.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
