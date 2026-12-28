# OpenCityscape

Independent Rust tooling and modding suite for *Carnivores: Cityscape* (Serious Engine 1, Build 10000): [https://github.com/isaiahboland-dotcom/Open-Cityscape](https://github.com/isaiahboland-dotcom/Open-Cityscape).

## Workspace Layout

- `crates/se1-import` — Independent Rust decoders/encoders for `.tex` (v3/v4), `.mdl` (V007–V010), `.wld` (Build 10000), and non-destructive `.gro` override archive packing, plus CLI tools:
  - `se1-validate` — validates `.tex`, `.mdl`, and `.wld` assets to EOF.
  - `se1-pack` — converts PNG→`.tex`, OBJ and animated bundles→V010 `.mdl` (`obj2mdl`, `mdl2anim`, `anim2mdl`), and packs override `.gro` archives.
- `crates/opencityscape-studio` — Cross-platform `eframe`/`egui` GUI modding suite for browsing, previewing, round-tripping, and exporting non-destructive `.gro` override mods.
- `tools/gro-inspector` — Utility for inspecting `.gro` archive contents.

Specifications live under `docs/specs/` with GPL-2.0 provenance tracked in `docs/specs/PROVENANCE.md`.

## Downloading Pre-Built Binaries

Standalone executables are published on [GitHub Releases](https://github.com/isaiahboland-dotcom/Open-Cityscape/releases)—no Rust installation required. Download the archive for your platform along with `SHA256SUMS.txt` if you want to verify the download:

- **Windows (x86_64):** `opencityscape-studio-<version>-windows-x86_64.zip`
- **Linux (x86_64):** `opencityscape-studio-<version>-linux-x86_64.tar.gz`

Each archive includes `opencityscape-studio` (`.exe` on Windows), the `se1-pack` CLI (`.exe` on Windows), `README.md`, and `LICENSE` (when present).

## Building & Testing

Run all workspace unit tests:

```bash
cargo test --workspace
```

Build the release binaries (`opencityscape-studio` and `se1-pack`):

```bash
cargo build --release -p opencityscape-studio -p se1-import --bin opencityscape-studio --bin se1-pack
```

## Running OpenCityscape Studio

Launch and pick a *Carnivores: Cityscape* install directory from the top bar, or pass it directly via `--game-dir`:

```bash
cargo run --release -p opencityscape-studio -- --game-dir /path/to/CarnivoresCityscape
```

### Workflow

1. Browse and filter assets (`All`, `.tex`, `.mdl`, `.wld`, `Staged`) across `Carnivores_CS_1_00.gro`, `Carnivores_CS_Sound.gro`, and loose files.
2. Inspect assets:
   - **`.tex`**: mip0 RGBA preview over a checkerboard, metadata, **Export PNG**, and **Replace from PNG** (encodes v4 `.tex` and stages in memory).
   - **`.mdl`**: interactive orbit/zoom `egui::Painter` preview, animation sequence selector, **Play**/**Pause** playback, sequence/model frame scrubbing, metadata inspection, **Export OBJ...**, **Export Animated Bundle...**, **Replace from Static OBJ...**, and **Replace from Anim Manifest...** (encodes static or multi-frame animated V010 `.mdl` and stages in memory).
   - **`.wld`**: read-only summary statistics and searchable entity class table.
3. Click **Export Override .gro (N)...** in the top bar to write a non-destructive override `.gro` archive. Retail files are never modified on disk.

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

# Pack a directory tree into a non-destructive override .gro archive
se1-pack pack-gro output/ my_mod_override.gro [--store]
```

### Animated `.mdl` Bundle (`manifest.json` + per-frame OBJ)

- `mdl2anim` exports `manifest.json` alongside per-frame OBJ files (`frame_NNNN.obj`). Frame 0 provides shared mesh topology, UVs, and multi-surface `usemtl` material assignments; subsequent frames provide per-frame vertex positions with matching vertex counts.
- `manifest.json` preserves animation sequences (names, `secs_per_frame`, `frame_indices`), surface material properties (`surfaces`), collision boxes and `collide_as_cube`, and attachment points (anchor vertex indices and relative placements).
- When overriding texture dimensions on `anim2mdl`, `--mex-width` and `--mex-height` must be supplied together.

To install an override mod, drop the generated `.gro` file into your *Carnivores: Cityscape* install directory alongside the retail archives. To uninstall, remove the `.gro` file—retail files are never modified.

## Provenance & Legal Notice

No retail executables or DLLs are disassembled, decompiled, or inspected, and no retail game assets are included in this repository. Format specifications under `docs/specs/` are derived from `Croteam-official/Serious-Engine` (GPL-2.0) and empirical archive inspection, with consulted source files tracked in [docs/specs/PROVENANCE.md](docs/specs/PROVENANCE.md).

This was produced with the help of Gemini
