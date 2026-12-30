# OpenCityscape

Independent Rust tooling and modding suite for *Carnivores: Cityscape* (Serious Engine 1, Build 10000): [https://github.com/isaiahboland-dotcom/Open-Cityscape](https://github.com/isaiahboland-dotcom/Open-Cityscape).

## Workspace Layout

- `crates/se1-import` — Independent Rust decoders/encoders for `.tex` (v3/v4), `.mdl` (V007–V010), `.wld` (Build 10000; including structural brush/BSP parsing `wld_brush.rs`, `ENT4`/`CSoundObject` decoding, lossless round-trip encoder `wld_encode.rs`, and JSON v1 exporter/patcher `wld_json.rs`), and non-destructive `.gro` override archive packing, plus CLI tools:
  - `se1-validate` — validates `.tex`, `.mdl`, and `.wld` assets to EOF.
  - `se1-pack` — converts PNG→`.tex`, OBJ and animated bundles→V010 `.mdl` (`obj2mdl`, `mdl2anim`, `anim2mdl`), `.wld`↔JSON v1 patches (`wld2json`, `json2wld`), `.wld`→OBJ (`wld2obj`), and packs override `.gro` archives.
- `crates/opencityscape-studio` — Cross-platform `eframe`/`egui` GUI modding suite (with textured 3D `.wld` viewport, 3D entity picking, brush texture swaps, raw asset editing, `.gro` import/pack, standalone converter, and direct Engine launch) for browsing, previewing, round-tripping, and exporting non-destructive `.gro` override mods.
- `crates/opencityscape-engine` — GPU-accelerated runtime vertical slice (`opencityscape-engine`): renders `.wld` worlds with textured brushes and animated `.mdl` entities, with first-person walk/noclip and collision, combat/weapon viewmodels, dinosaur AI, and a double-click interactive launcher.
- `tools/gro-inspector` — Utility for inspecting `.gro` archive contents.

Specifications live under `docs/specs/` with GPL-2.0 provenance tracked in `docs/specs/PROVENANCE.md`.

## Downloading Pre-Built Binaries

Standalone executables are published on [GitHub Releases](https://github.com/isaiahboland-dotcom/Open-Cityscape/releases)—no Rust installation required. Download the archive for your platform along with `SHA256SUMS.txt` if you want to verify the download:

- **Windows (x86_64):** `opencityscape-studio-<version>-windows-x86_64.zip`
- **Linux (x86_64):** `opencityscape-studio-<version>-linux-x86_64.tar.gz`

Each archive includes `opencityscape-studio`, `opencityscape-engine` (`.exe` on Windows), the `se1-pack` CLI (`.exe` on Windows), `README.md`, and `LICENSE` (when present).

## Building & Testing

Run all workspace unit tests:

```bash
cargo test --workspace
```

Build the release binaries (`opencityscape-studio`, `opencityscape-engine`, and `se1-pack`):

```bash
cargo build --release -p opencityscape-studio -p opencityscape-engine -p se1-import --bin opencityscape-studio --bin opencityscape-engine --bin se1-pack
```

## Running OpenCityscape Engine (v0.3.0 Vertical Slice)

Double-click `opencityscape-engine` (or run it without `--data`/`--map`) to open an interactive launcher with folder, map, and override `.gro` pickers (it remembers the last game directory). You can also launch any map directly from Studio via **Play Map in Engine** (which automatically exports staged overrides to a temporary `.gro` passed via `--override-gro`).

For CLI use:

```bash
cargo run --release -p opencityscape-engine -- --data /path/to/CarnivoresCityscape --map DM_01_CS.wld
cargo run --release -p opencityscape-engine -- --data /path/to/CarnivoresCityscape --map _2_CityScape.wld
cargo run --release -p opencityscape-engine -- --data /path/to/CarnivoresCityscape --map _2_CityScape.wld --override-gro my_mod_override.gro
```

`--map` accepts a file path or a map name resolved through the `.gro`/loose-file VFS. `--override-gro <mod.gro>` is repeatable and overrides directory `.gro` and loose files. Add `--dry-run` (with `--data` and `--map`) to load the map and run a headless walk simulation without opening a window. Requires OpenGL 3.2+ (or GLES 3.0).

Controls: click to capture the mouse (`Esc` releases; without capture, click-drag looks around), `WASD`/arrows move, `Shift` sprint, `Space` jump, `V` or `F1` toggles Walk (collision + gravity) and Noclip (free-fly; `Ctrl` descends), `Left-click` fires, `1`–`4` or scroll wheel switches weapons (pistol, shotgun, assault rifle, sniper), and `R` respawns. The HUD shows FPS, map, position, loaded brush/entity/texture counts, movement mode, crosshair hit flash, player HP, active weapon, alive/killed dinosaur counter, and damage/death overlays. Spawn uses the map's `PlayerMarker` entity (falling back to the first sector center).

## Running OpenCityscape Studio

Launch and pick a *Carnivores: Cityscape* install directory from the top bar (the last opened directory is remembered automatically), or pass it directly via `--game-dir`:

```bash
cargo run --release -p opencityscape-studio -- --game-dir /path/to/CarnivoresCityscape
```

### Workflow

1. Browse and filter assets (`All`, `.tex`, `.mdl`, `.wld`, `Staged`) across `Carnivores_CS_1_00.gro`, `Carnivores_CS_Sound.gro`, and loose files.
2. Inspect assets:
   - **`.tex`**: mip0 RGBA preview over a checkerboard, metadata, **Export PNG**, and **Replace from PNG** (encodes v4 `.tex` and stages in memory).
   - **`.mdl`**: interactive orbit/zoom `egui::Painter` preview, animation sequence selector, **Play**/**Pause** playback, sequence/model frame scrubbing, metadata inspection, **Export OBJ...**, **Export Animated Bundle...**, **Replace from Static OBJ...**, and **Replace from Anim Manifest...** (encodes static or multi-frame animated V010 `.mdl` and stages in memory).
   - **`.wld`**: textured 3D viewport with 3D entity picking and **Reset Camera**, **World Metadata** editing, **Brush Textures** swapping, searchable/filterable entity class list, entity placement and rotation (`H, P, B`) editing, typed property editing, **Clone Entity** / **Delete Entity**, **Stage Changes** (non-destructive VFS override staging), **Export WLD JSON...**, **Export Map OBJ...**, **Apply WLD Patch...**, **Play Map in Engine**, and **Revert Override**.
   - **Raw assets**: **Export Raw...** and **Replace Raw File...** for arbitrary files in the VFS.
3. Use the **Mod** menu to **Add New Asset...**, **Import Override .gro...** (reopen an existing mod `.gro` into staged overrides), or **Pack Folder into Override .gro...**, and use **Tools → Standalone Converter...** for GUI conversion workflows without the CLI.
4. Click **Export Override .gro (N)...** in the top bar to write a non-destructive override `.gro` archive. Confirmation guards prompt before switching away from a dirty `.wld`, reverting all staged overrides, or closing Studio with unsaved edits. Retail files are never modified on disk.

## Batch Modding with `se1-pack`

For scripted or bulk asset replacement, use `se1-pack`:

```bash
# Convert a PNG image into a v4 .tex texture
se1-pack png2tex input.png output/Textures/example.tex [--no-prefer-32bit] [--no-anim]

# Convert a static OBJ mesh into a V010 .mdl model
se1-pack obj2mdl input.obj output/Models/example.mdl [--mex-width N] [--mex-height N] [--surface NAME]

# Export an animated (or static) .mdl into a manifest.json + per-frame OBJ bundle
se1-pack mdl2anim input.mdl output_bundle/ [--mip N]

# Encode a manifest.json + per-frame OBJ bundle into a V010 .mdl
se1-pack anim2mdl output_bundle/manifest.json output/Models/example.mdl [--mex-width N] [--mex-height N]

# Export a .wld world into a JSON v1 document
se1-pack wld2json input.wld world.json

# Apply a JSON v1 patch to a base .wld and write the modified .wld
se1-pack json2wld base.wld patch.json output/Worlds/example.wld

# Export .wld brush geometry to a Wavefront OBJ mesh
se1-pack wld2obj input.wld output.obj

# Pack a directory tree into a non-destructive override .gro archive
se1-pack pack-gro output/ my_mod_override.gro [--store]
```

### `.wld` Modding Workflow (JSON v1 Patching)

- `wld2json` exports world metadata, brush dictionary texture entries, and entities (placements, flags, typed properties) to a JSON v1 document.
- `json2wld` applies a JSON v1 patch on top of an original base `.wld` file, preserving the `BRAR ... EOAR` (and optional `TRAR ... EOTA`) payloads verbatim so brush geometry, BSP trees, shadow maps, and portal-sector links remain intact.
- Edited `.wld` files can be staged directly in `opencityscape-studio` via **Stage Changes** or **Apply WLD Patch...** and exported inside a non-destructive override `.gro` archive.

### Animated `.mdl` Bundle (`manifest.json` + per-frame OBJ)

- `mdl2anim` exports `manifest.json` alongside per-frame OBJ files (`frame_NNNN.obj`). Frame 0 provides shared mesh topology, UVs, and multi-surface `usemtl` material assignments; subsequent frames provide per-frame vertex positions with matching vertex counts.
- `manifest.json` preserves animation sequences (names, `secs_per_frame`, `frame_indices`), surface material properties (`surfaces`), collision boxes and `collide_as_cube`, and attachment points (anchor vertex indices and relative placements).
- When overriding texture dimensions on `anim2mdl`, `--mex-width` and `--mex-height` must be supplied together.

To install an override mod, drop the generated `.gro` file into your *Carnivores: Cityscape* install directory alongside the retail archives. To uninstall, remove the `.gro` file—retail files are never modified.

## Provenance & Legal Notice

No retail executables or DLLs are disassembled, decompiled, or inspected, and no retail game assets are included in this repository. Format specifications under `docs/specs/` are derived from `Croteam-official/Serious-Engine` (GPL-2.0) and empirical archive inspection, with consulted source files tracked in [docs/specs/PROVENANCE.md](docs/specs/PROVENANCE.md).

This was produced with the help of Gemini
