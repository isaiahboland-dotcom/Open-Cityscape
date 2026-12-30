use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use se1_import::gro::{pack_override, GroCompression, GroPackOptions};
use se1_import::mdl::{
    encode_manifest_to_v10, encode_static_v10, export_mdl_to_anim_dir, MdlEncodeOptions, MdlFile,
};
use se1_import::tex::{encode_png_to_v4, TexEncodeOptions, TexFile};
use se1_import::wld::{export_wld_to_json, patch_wld_bytes_from_json, WldFile};

fn usage() -> &'static str {
    "usage:\n  \
     se1-pack png2tex <input.png> <output.tex> [--no-prefer-32bit] [--no-anim]\n  \
     se1-pack obj2mdl <input.obj> <output.mdl> [--mex-width N] [--mex-height N] [--surface NAME]\n  \
     se1-pack anim2mdl <manifest.json> <output.mdl> [--mex-width N] [--mex-height N]\n  \
     se1-pack mdl2anim <input.mdl> <output-dir> [--mip N]\n  \
     se1-pack wld2json <input.wld> <output.json>\n  \
     se1-pack json2wld <base.wld> <patch.json> <output.wld>\n  \
     se1-pack wld2obj <input.wld> <output.obj>\n  \
     se1-pack pack-gro <input-dir> <output.gro> [--store]"
}

fn ensure_parent_dir(path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("create dir {}: {e}", parent.display()))?;
        }
    }
    Ok(())
}

fn cmd_png2tex(args: &[String]) -> Result<(), String> {
    if args.len() < 2 {
        return Err(usage().to_string());
    }
    let input = Path::new(&args[0]);
    let output = Path::new(&args[1]);
    let mut opts = TexEncodeOptions::default();
    for flag in &args[2..] {
        match flag.as_str() {
            "--no-prefer-32bit" => opts.prefer_32bit = false,
            "--no-anim" => opts.include_default_anim = false,
            other => return Err(format!("unknown flag for png2tex: {other}")),
        }
    }

    let png_bytes = fs::read(input).map_err(|e| format!("read {}: {e}", input.display()))?;
    let tex_bytes = encode_png_to_v4(&png_bytes, opts).map_err(|e| e.to_string())?;
    let parsed = TexFile::parse(&tex_bytes).map_err(|e| format!("round-trip check failed: {e}"))?;
    ensure_parent_dir(output)?;
    fs::write(output, &tex_bytes).map_err(|e| format!("write {}: {e}", output.display()))?;

    let meta = parsed
        .meta
        .as_ref()
        .ok_or("missing texture metadata after round-trip")?;
    println!(
        "png2tex: {} -> {} ({}x{}, v{}, mips={}, alpha={}, {} bytes)",
        input.display(),
        output.display(),
        meta.pix_width,
        meta.pix_height,
        parsed.version,
        meta.fine_mip_levels,
        meta.has_alpha(),
        tex_bytes.len()
    );
    Ok(())
}

fn cmd_obj2mdl(args: &[String]) -> Result<(), String> {
    if args.len() < 2 {
        return Err(usage().to_string());
    }
    let input = Path::new(&args[0]);
    let output = Path::new(&args[1]);
    let mut opts = MdlEncodeOptions::default();
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--mex-width" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or("--mex-width requires an integer argument")?;
                opts.mex_width = val
                    .parse()
                    .map_err(|_| format!("invalid --mex-width: {val}"))?;
            }
            "--mex-height" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or("--mex-height requires an integer argument")?;
                opts.mex_height = val
                    .parse()
                    .map_err(|_| format!("invalid --mex-height: {val}"))?;
            }
            "--surface" => {
                i += 1;
                opts.surface_name = args
                    .get(i)
                    .ok_or("--surface requires a name argument")?
                    .clone();
            }
            other => return Err(format!("unknown flag for obj2mdl: {other}")),
        }
        i += 1;
    }

    let obj_text =
        fs::read_to_string(input).map_err(|e| format!("read {}: {e}", input.display()))?;
    let mdl_bytes = encode_static_v10(&obj_text, &opts).map_err(|e| e.to_string())?;
    let parsed = MdlFile::parse(&mdl_bytes).map_err(|e| format!("round-trip check failed: {e}"))?;
    ensure_parent_dir(output)?;
    fs::write(output, &mdl_bytes).map_err(|e| format!("write {}: {e}", output.display()))?;

    println!(
        "obj2mdl: {} -> {} ({}, {}, verts={}, tris={}, tvx={}, {} bytes)",
        input.display(),
        output.display(),
        parsed.version.as_str(),
        parsed.vertex_format.as_str(),
        parsed.vertex_count,
        parsed.mips[0].polygons.len(),
        parsed.mips[0].tex_vertices.len(),
        mdl_bytes.len()
    );
    Ok(())
}

fn cmd_anim2mdl(args: &[String]) -> Result<(), String> {
    if args.len() < 2 {
        return Err(usage().to_string());
    }
    let manifest_path = Path::new(&args[0]);
    let output = Path::new(&args[1]);
    let mut mex_w: Option<i32> = None;
    let mut mex_h: Option<i32> = None;
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--mex-width" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or("--mex-width requires an integer argument")?;
                mex_w = Some(
                    val.parse()
                        .map_err(|_| format!("invalid --mex-width: {val}"))?,
                );
            }
            "--mex-height" => {
                i += 1;
                let val = args
                    .get(i)
                    .ok_or("--mex-height requires an integer argument")?;
                mex_h = Some(
                    val.parse()
                        .map_err(|_| format!("invalid --mex-height: {val}"))?,
                );
            }
            other => return Err(format!("unknown flag for anim2mdl: {other}")),
        }
        i += 1;
    }

    let mex_override = match (mex_w, mex_h) {
        (Some(w), Some(h)) => Some((w, h)),
        (None, None) => None,
        _ => {
            return Err("both --mex-width and --mex-height must be specified together".to_string())
        }
    };

    let mdl_bytes =
        encode_manifest_to_v10(manifest_path, mex_override).map_err(|e| e.to_string())?;
    let parsed = MdlFile::parse(&mdl_bytes).map_err(|e| format!("round-trip check failed: {e}"))?;
    ensure_parent_dir(output)?;
    fs::write(output, &mdl_bytes).map_err(|e| format!("write {}: {e}", output.display()))?;

    println!(
        "anim2mdl: {} -> {} ({}, {}, verts={}, frames={}, anims={}, surfaces={}, attachments={}, {} bytes)",
        manifest_path.display(),
        output.display(),
        parsed.version.as_str(),
        parsed.vertex_format.as_str(),
        parsed.vertex_count,
        parsed.frame_count,
        parsed.anim.animations.len(),
        parsed.mips[0].surfaces.len(),
        parsed.attachments.len(),
        mdl_bytes.len()
    );
    Ok(())
}

fn cmd_mdl2anim(args: &[String]) -> Result<(), String> {
    if args.len() < 2 {
        return Err(usage().to_string());
    }
    let input = Path::new(&args[0]);
    let output_dir = Path::new(&args[1]);
    let mut mip_index: usize = 0;
    let mut i = 2;
    while i < args.len() {
        match args[i].as_str() {
            "--mip" => {
                i += 1;
                let val = args.get(i).ok_or("--mip requires an integer argument")?;
                mip_index = val.parse().map_err(|_| format!("invalid --mip: {val}"))?;
            }
            other => return Err(format!("unknown flag for mdl2anim: {other}")),
        }
        i += 1;
    }

    let bytes = fs::read(input).map_err(|e| format!("read {}: {e}", input.display()))?;
    let mdl = MdlFile::parse(&bytes).map_err(|e| e.to_string())?;
    let manifest =
        export_mdl_to_anim_dir(&mdl, mip_index, output_dir).map_err(|e| e.to_string())?;

    println!(
        "mdl2anim: {} -> {} (mip={}, verts={}, frames={}, anims={}, surfaces={}, attachments={})",
        input.display(),
        output_dir.display(),
        mip_index,
        mdl.vertex_count,
        manifest.frames.len(),
        manifest.animations.len(),
        manifest.surfaces.len(),
        manifest.attachments.len()
    );
    Ok(())
}

fn collect_files(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("read_dir {}: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("dir entry error: {e}"))?;
        let path = entry.path();
        if path.is_dir() {
            collect_files(root, &path, out)?;
        } else if path.is_file() {
            let rel = path
                .strip_prefix(root)
                .map_err(|e| format!("strip_prefix {}: {e}", path.display()))?;
            let rel_str = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            out.push((rel_str, path));
        }
    }
    Ok(())
}

fn cmd_wld2json(args: &[String]) -> Result<(), String> {
    if args.len() != 2 {
        return Err(usage().to_string());
    }
    let input = Path::new(&args[0]);
    let output = Path::new(&args[1]);
    let bytes = fs::read(input).map_err(|e| format!("read {}: {e}", input.display()))?;
    let wld = WldFile::parse(&bytes).map_err(|e| e.to_string())?;
    let json = export_wld_to_json(&wld);
    ensure_parent_dir(output)?;
    fs::write(output, json.as_bytes()).map_err(|e| format!("write {}: {e}", output.display()))?;
    println!(
        "wld2json: {} -> {} (brushes={}, entities={}, brush_textures={}, {} bytes)",
        input.display(),
        output.display(),
        wld.brushes.len(),
        wld.entities.len(),
        wld.brush_dict_entries.len(),
        json.len()
    );
    Ok(())
}

fn cmd_json2wld(args: &[String]) -> Result<(), String> {
    if args.len() != 3 {
        return Err(usage().to_string());
    }
    let base_path = Path::new(&args[0]);
    let patch_path = Path::new(&args[1]);
    let output = Path::new(&args[2]);
    let base_bytes =
        fs::read(base_path).map_err(|e| format!("read {}: {e}", base_path.display()))?;
    let patch_json = fs::read_to_string(patch_path)
        .map_err(|e| format!("read {}: {e}", patch_path.display()))?;
    let (wld_bytes, summary) =
        patch_wld_bytes_from_json(&base_bytes, &patch_json).map_err(|e| e.to_string())?;
    ensure_parent_dir(output)?;
    fs::write(output, &wld_bytes).map_err(|e| format!("write {}: {e}", output.display()))?;
    println!(
        "json2wld: {} + {} -> {} (world_updated={}, textures_swapped={}, modified={}, added={}, removed={}, {} bytes)",
        base_path.display(),
        patch_path.display(),
        output.display(),
        summary.world_updated,
        summary.brush_textures_swapped,
        summary.entities_modified,
        summary.entities_added,
        summary.entities_removed,
        wld_bytes.len()
    );
    Ok(())
}

fn cmd_wld2obj(args: &[String]) -> Result<(), String> {
    if args.len() != 2 {
        return Err(usage().to_string());
    }
    let input = Path::new(&args[0]);
    let output = Path::new(&args[1]);
    let bytes = fs::read(input).map_err(|e| format!("read {}: {e}", input.display()))?;
    let wld = WldFile::parse(&bytes).map_err(|e| e.to_string())?;
    let stats = wld.stats();
    let obj = wld.to_obj();
    ensure_parent_dir(output)?;
    fs::write(output, obj.as_bytes()).map_err(|e| format!("write {}: {e}", output.display()))?;
    println!(
        "wld2obj: {} -> {} (brushes={}, sectors={}, polygons={}, vertices={}, {} bytes)",
        input.display(),
        output.display(),
        stats.brushes,
        stats.sectors,
        stats.polygons,
        stats.vertices,
        obj.len()
    );
    Ok(())
}

fn cmd_pack_gro(args: &[String]) -> Result<(), String> {
    if args.len() < 2 {
        return Err(usage().to_string());
    }
    let input_dir = Path::new(&args[0]);
    let output = Path::new(&args[1]);
    let mut opts = GroPackOptions::default();
    for flag in &args[2..] {
        match flag.as_str() {
            "--store" => opts.compression = GroCompression::Stored,
            other => return Err(format!("unknown flag for pack-gro: {other}")),
        }
    }

    if !input_dir.is_dir() {
        return Err(format!(
            "input directory does not exist: {}",
            input_dir.display()
        ));
    }
    let mut files = Vec::new();
    collect_files(input_dir, input_dir, &mut files)?;
    files.sort_by(|a, b| a.0.cmp(&b.0));

    let mut entries = Vec::with_capacity(files.len());
    for (rel, path) in &files {
        let bytes = fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
        entries.push((rel.clone(), bytes));
    }

    let gro_bytes = pack_override(entries, opts).map_err(|e| e.to_string())?;
    ensure_parent_dir(output)?;
    fs::write(output, &gro_bytes).map_err(|e| format!("write {}: {e}", output.display()))?;

    println!(
        "pack-gro: {} -> {} ({} files, {} bytes)",
        input_dir.display(),
        output.display(),
        files.len(),
        gro_bytes.len()
    );
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((cmd, rest)) = args.split_first() else {
        eprintln!("{}", usage());
        return ExitCode::FAILURE;
    };

    let res = match cmd.as_str() {
        "png2tex" => cmd_png2tex(rest),
        "obj2mdl" => cmd_obj2mdl(rest),
        "anim2mdl" => cmd_anim2mdl(rest),
        "mdl2anim" => cmd_mdl2anim(rest),
        "wld2json" => cmd_wld2json(rest),
        "json2wld" => cmd_json2wld(rest),
        "wld2obj" => cmd_wld2obj(rest),
        "pack-gro" => cmd_pack_gro(rest),
        "-h" | "--help" | "help" => {
            println!("{}", usage());
            Ok(())
        }
        other => Err(format!("unknown subcommand '{other}'\n{}", usage())),
    };

    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
