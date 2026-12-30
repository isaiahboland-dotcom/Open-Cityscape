use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use eframe::egui::{self, Color32, RichText};
use eframe::glow;
use opencityscape_engine::app::EngineApp;
use opencityscape_engine::gpu::GpuRenderer;
use opencityscape_engine::sim::settle_and_walk;
use opencityscape_engine::vfs::Vfs;
use opencityscape_engine::world::LoadedWorld;

const USAGE: &str = "\
opencityscape-engine: GPU-accelerated .wld + animated .mdl vertical slice

USAGE:
    opencityscape-engine [--data <install dir>] [--map <map.wld>] [--override-gro <mod.gro>]... [--dry-run]

When --data or --map is omitted (and --dry-run is not set), an interactive launcher opens.

OPTIONS:
    --data <dir>           Carnivores: Cityscape install directory (.gro archives and loose files)
    --map <map>            Map file path, or a map name resolved through the VFS (e.g. DM_01_CS.wld)
    --override-gro <file>  Override .gro archive (repeatable; overrides directory .gro and loose files)
    --dry-run              Load the map, resolve assets, run a headless walk simulation, and exit (requires --data and --map)
    -h, --help             Show this help

CONTROLS:
    Mouse look (click to capture, Esc to release), WASD move, Shift sprint, Space jump,
    V or F1 toggle Walk (collision + gravity) / Noclip (free-fly, Ctrl descends),
    Left-click fire, 1-4 / Scroll switch weapon, R respawn";

struct Args {
    data: Option<PathBuf>,
    map: Option<String>,
    override_gros: Vec<PathBuf>,
    dry_run: bool,
}

fn parse_args() -> Result<Option<Args>, String> {
    let mut data = None;
    let mut map = None;
    let mut override_gros = Vec::new();
    let mut dry_run = false;
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--dry-run" => dry_run = true,
            "--data" => data = Some(PathBuf::from(it.next().ok_or("--data requires a value")?)),
            "--map" => map = Some(it.next().ok_or("--map requires a value")?),
            "--override-gro" => {
                override_gros.push(PathBuf::from(
                    it.next().ok_or("--override-gro requires a value")?,
                ));
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    if dry_run && (data.is_none() || map.is_none()) {
        return Err("--dry-run requires both --data <dir> and --map <map.wld>".to_string());
    }
    Ok(Some(Args {
        data,
        map,
        override_gros,
        dry_run,
    }))
}

fn config_path() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let appdata = std::env::var_os("APPDATA")?;
        if appdata.is_empty() {
            return None;
        }
        return Some(
            PathBuf::from(appdata)
                .join("opencityscape")
                .join("studio.cfg"),
        );
    }
    #[cfg(not(windows))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            if !xdg.is_empty() {
                return Some(PathBuf::from(xdg).join("opencityscape").join("studio.cfg"));
            }
        }
        let home = std::env::var_os("HOME")?;
        if home.is_empty() {
            return None;
        }
        Some(
            PathBuf::from(home)
                .join(".config")
                .join("opencityscape")
                .join("studio.cfg"),
        )
    }
}

fn read_last_game_dir() -> Option<PathBuf> {
    let path = config_path()?;
    let text = fs::read_to_string(path).ok()?;
    for line in text.lines() {
        if let Some(val) = line.strip_prefix("last_game_dir=") {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Some(PathBuf::from(trimmed));
            }
        }
    }
    None
}

fn write_last_game_dir(dir: &Path) {
    let Some(path) = config_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let entry = format!("last_game_dir={}", dir.display());
    let mut lines: Vec<String> = fs::read_to_string(&path)
        .ok()
        .map(|s| s.lines().map(String::from).collect())
        .unwrap_or_default();
    let mut replaced = false;
    for line in &mut lines {
        if line.starts_with("last_game_dir=") {
            *line = entry.clone();
            replaced = true;
            break;
        }
    }
    if !replaced {
        lines.push(entry);
    }
    let mut out = lines.join("\n");
    out.push('\n');
    let _ = fs::write(&path, out);
}

struct LauncherState {
    gl: Arc<glow::Context>,
    game_dir: Option<PathBuf>,
    override_gros: Vec<PathBuf>,
    vfs: Option<Vfs>,
    maps: Vec<String>,
    filter: String,
    selected_map: Option<String>,
    error: Option<String>,
}

impl LauncherState {
    fn new(
        gl: Arc<glow::Context>,
        initial_dir: Option<PathBuf>,
        override_gros: Vec<PathBuf>,
        initial_map: Option<String>,
    ) -> Self {
        let game_dir = initial_dir.or_else(|| read_last_game_dir().filter(|p| p.is_dir()));
        let mut state = Self {
            gl,
            game_dir,
            override_gros,
            vfs: None,
            maps: Vec::new(),
            filter: String::new(),
            selected_map: initial_map,
            error: None,
        };
        if state.game_dir.is_some() {
            state.reindex();
        }
        state
    }

    fn reindex(&mut self) {
        self.error = None;
        self.vfs = None;
        self.maps.clear();
        let Some(dir) = self.game_dir.as_deref() else {
            return;
        };
        match Vfs::open_with_overrides(dir, &self.override_gros) {
            Ok(vfs) => {
                self.maps = vfs.list_maps();
                if self.selected_map.is_none() {
                    self.selected_map = self.maps.first().cloned();
                }
                self.vfs = Some(vfs);
            }
            Err(e) => {
                self.error = Some(e);
            }
        }
    }

    fn try_launch(&mut self, ctx: &egui::Context) -> Option<EngineApp> {
        let vfs = match self.vfs.as_ref() {
            Some(v) => v,
            None => {
                self.error = Some("Select a valid game folder before launching.".to_string());
                return None;
            }
        };
        let map = match self.selected_map.as_deref() {
            Some(m) if !m.is_empty() => m,
            _ => {
                self.error = Some("Select a .wld map before launching.".to_string());
                return None;
            }
        };
        let world = match LoadedWorld::load(vfs, map) {
            Ok(w) => w,
            Err(e) => {
                self.error = Some(e);
                return None;
            }
        };
        let renderer = match GpuRenderer::new(Arc::clone(&self.gl), &world) {
            Ok(r) => r,
            Err(e) => {
                self.error = Some(e);
                return None;
            }
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!(
            "OpenCityscape Engine - {}",
            world.map_name
        )));
        self.error = None;
        Some(EngineApp::new(world, renderer))
    }

    fn ui(&mut self, ctx: &egui::Context) -> Option<EngineApp> {
        let mut launch_requested = false;
        let mut reindex_needed = false;

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("OpenCityscape Engine");
            ui.add_space(6.0);

            // Game folder selection
            ui.horizontal(|ui| {
                ui.label("Game folder:");
                let dir_text = self
                    .game_dir
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "(none selected)".to_string());
                ui.monospace(dir_text);
                if ui.button("Select Game Folder...").clicked() {
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        write_last_game_dir(&dir);
                        self.game_dir = Some(dir);
                        reindex_needed = true;
                    }
                }
            });

            ui.add_space(6.0);

            // Override .gro archives
            ui.horizontal(|ui| {
                ui.label("Override .gro:");
                if ui.button("Add Override .gro...").clicked() {
                    if let Some(gro) = rfd::FileDialog::new()
                        .add_filter("GRO Archive", &["gro"])
                        .pick_file()
                    {
                        self.override_gros.push(gro);
                        reindex_needed = true;
                    }
                }
                if !self.override_gros.is_empty() && ui.button("Clear").clicked() {
                    self.override_gros.clear();
                    reindex_needed = true;
                }
            });
            if !self.override_gros.is_empty() {
                ui.indent("override_gros", |ui| {
                    for gro in &self.override_gros {
                        ui.monospace(gro.display().to_string());
                    }
                });
            }

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);

            // Search + Browse Loose .wld
            ui.horizontal(|ui| {
                ui.label("Filter maps:");
                ui.text_edit_singleline(&mut self.filter);
                if ui.button("Browse Loose .wld...").clicked() {
                    if let Some(wld) = rfd::FileDialog::new()
                        .add_filter("World File", &["wld"])
                        .pick_file()
                    {
                        self.selected_map = Some(wld.display().to_string());
                    }
                }
            });

            ui.add_space(6.0);

            // Map list
            let filter_lc = self.filter.trim().to_ascii_lowercase();
            let list_height = (ui.available_height() - 72.0).max(120.0);
            egui::ScrollArea::vertical()
                .max_height(list_height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if self.vfs.is_none() {
                        ui.weak("Select a game folder to list available .wld maps.");
                    } else if self.maps.is_empty() {
                        ui.weak("No .wld maps found in the indexed VFS.");
                    } else {
                        for map in &self.maps {
                            if !filter_lc.is_empty()
                                && !map.to_ascii_lowercase().contains(&filter_lc)
                            {
                                continue;
                            }
                            let is_selected = self.selected_map.as_deref() == Some(map.as_str());
                            let resp = ui.selectable_label(is_selected, map);
                            if resp.clicked() {
                                self.selected_map = Some(map.clone());
                            }
                            if resp.double_clicked() {
                                self.selected_map = Some(map.clone());
                                launch_requested = true;
                            }
                        }
                    }
                });

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let can_launch = self.vfs.is_some() && self.selected_map.is_some();
                if ui
                    .add_enabled(can_launch, egui::Button::new("Launch"))
                    .clicked()
                {
                    launch_requested = true;
                }
                if let Some(sel) = &self.selected_map {
                    ui.monospace(sel);
                }
            });

            if let Some(err) = &self.error {
                ui.add_space(6.0);
                ui.label(RichText::new(err).color(Color32::from_rgb(235, 80, 80)));
            }
        });

        if reindex_needed {
            self.reindex();
        }
        if launch_requested {
            return self.try_launch(ctx);
        }
        None
    }
}

enum EngineShell {
    Launcher(Box<LauncherState>),
    Playing(Box<EngineApp>),
}

impl eframe::App for EngineShell {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        match self {
            EngineShell::Launcher(launcher) => {
                if let Some(app) = launcher.ui(ctx) {
                    *self = EngineShell::Playing(Box::new(app));
                }
            }
            EngineShell::Playing(app) => app.update(ctx, frame),
        }
    }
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
    if let (Some(data), Some(map)) = (&args.data, &args.map) {
        eprintln!("Indexing {} ...", data.display());
        let vfs = Vfs::open_with_overrides(data, &args.override_gros)?;
        eprintln!("Loading {map} ({} indexed assets) ...", vfs.len());
        let world = LoadedWorld::load(&vfs, map)?;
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

        write_last_game_dir(data);

        let options = eframe::NativeOptions {
            renderer: eframe::Renderer::Glow,
            depth_buffer: 24,
            viewport: egui::ViewportBuilder::default()
                .with_title(format!("OpenCityscape Engine - {}", world.map_name))
                .with_inner_size([1280.0, 720.0]),
            ..Default::default()
        };
        return eframe::run_native(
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
        .map_err(|e| format!("window/GL error: {e}"));
    }

    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        depth_buffer: 24,
        viewport: egui::ViewportBuilder::default()
            .with_title("OpenCityscape Engine - Launcher")
            .with_inner_size([960.0, 620.0]),
        ..Default::default()
    };
    let initial_dir = args.data;
    let initial_map = args.map;
    let override_gros = args.override_gros;
    eframe::run_native(
        "OpenCityscape Engine",
        options,
        Box::new(move |cc| {
            let gl = cc
                .gl
                .clone()
                .ok_or("no OpenGL context available from eframe")?;
            Ok(Box::new(EngineShell::Launcher(Box::new(
                LauncherState::new(gl, initial_dir, override_gros, initial_map),
            ))))
        }),
    )
    .map_err(|e| format!("window/GL error: {e}"))
}
