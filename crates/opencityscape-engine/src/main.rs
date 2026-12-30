use std::path::PathBuf;
use std::process::ExitCode;

use eframe::egui;
use opencityscape_engine::app::EngineApp;
use opencityscape_engine::gpu::GpuRenderer;
use opencityscape_engine::sim::settle_and_walk;
use opencityscape_engine::vfs::Vfs;
use opencityscape_engine::world::LoadedWorld;

const USAGE: &str = "\
opencityscape-engine: GPU-accelerated .wld + animated .mdl vertical slice

USAGE:
    opencityscape-engine --data <install dir> --map <map.wld> [--dry-run]

OPTIONS:
    --data <dir>   Carnivores: Cityscape install directory (.gro archives and loose files)
    --map <map>    Map file path, or a map name resolved through the VFS (e.g. DM_01_CS.wld)
    --dry-run      Load the map, resolve assets, run a headless walk simulation, and exit
    -h, --help     Show this help

CONTROLS:
    Mouse look (click to capture, Esc to release), WASD move, Shift sprint, Space jump,
    V or F1 toggle Walk (collision + gravity) / Noclip (free-fly, Ctrl descends),
    Left-click fire, 1-4 / Scroll switch weapon, R respawn";

struct Args {
    data: PathBuf,
    map: String,
    dry_run: bool,
}

fn parse_args() -> Result<Option<Args>, String> {
    let mut data = None;
    let mut map = None;
    let mut dry_run = false;
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--dry-run" => dry_run = true,
            "--data" => data = Some(it.next().ok_or("--data requires a value")?),
            "--map" => map = Some(it.next().ok_or("--map requires a value")?),
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    Ok(Some(Args {
        data: PathBuf::from(data.ok_or("missing required --data <dir>")?),
        map: map.ok_or("missing required --map <map.wld>")?,
        dry_run,
    }))
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(Some(a)) => a,
        Ok(None) => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            eprintln!("error: {e}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: Args) -> Result<(), String> {
    eprintln!("Indexing {} ...", args.data.display());
    let vfs = Vfs::open(&args.data)?;
    eprintln!("Loading {} ({} indexed assets) ...", args.map, vfs.len());
    let world = LoadedWorld::load(&vfs, &args.map)?;
    eprintln!(
        "Loaded: {} brushes, {} entities, {} render tris, {} collision tris, {}/{} textures, {} model instances ({} unique meshes, {} failed), {} actors, {} weapons",
        world.scene.brush_count,
        world.scene.entity_count,
        world.scene.render_triangles,
        world.scene.collision.triangle_count(),
        world.textures.len(),
        world.texture_requested,
        world.instances.len(),
        world.meshes.len(),
        world.model_failed,
        world.actors.len(),
        world.weapons.len(),
    );
    eprintln!(
        "Spawn: {:?} at {:?}, heading {:.0}",
        world.spawn.source, world.spawn.position, world.spawn.heading_deg
    );

    if args.dry_run {
        let r = settle_and_walk(&world.spawn, &world.scene.collision);
        eprintln!("Walk simulation: {r:?}");
        return Ok(());
    }

    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        depth_buffer: 24,
        viewport: egui::ViewportBuilder::default()
            .with_title(format!("OpenCityscape Engine - {}", world.map_name))
            .with_inner_size([1280.0, 720.0]),
        ..Default::default()
    };
    eframe::run_native(
        "OpenCityscape Engine",
        options,
        Box::new(move |cc| {
            let gl = cc
                .gl
                .clone()
                .ok_or("no OpenGL context available from eframe")?;
            let renderer = GpuRenderer::new(gl, &world)?;
            Ok(Box::new(EngineApp::new(world, renderer)))
        }),
    )
    .map_err(|e| format!("window/GL error: {e}"))
}
