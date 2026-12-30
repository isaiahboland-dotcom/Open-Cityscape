# Changelog

All notable changes to OpenCityscape are documented in this file.

## [0.3.0]

Consolidated release covering `.wld` editing tooling, structural world parsing, the textured Studio viewport, and the first playable runtime.

### Added
- **`.wld` round-trip and patching**: lossless byte-exact encoder (`wld_encode.rs`), JSON v1 export/patch (`wld_json.rs`), `se1-pack wld2json` / `json2wld`, and Studio **Export WLD JSON...** / **Apply WLD Patch...**.
- **Structural brush/BSP parsing** (`wld_brush.rs`): `BR3D` v14 brushes, mips, sectors, vertices/planes/edges, `BPOs` v4 polygons and triangulation, `LSHM`/`SHAL` shadow maps, `BSP0` trees, and `PSLS` portal-sector links, with `se1-pack wld2obj` OBJ export.
- **`ENT4` entity trailers and `CSoundObject`** decoding (`CLiveEntity`, `CRationalEntity`, verbatim tail tags, 80-byte sound parameter block).
- **`opencityscape-studio`**: textured 3D `.wld` viewport with mip-0 brush textures, 3D entity picking, and inline world-metadata/entity/property editors with clone, delete, stage, and revert.
- **`opencityscape-engine`** (new crate): GPU-accelerated playable vertical slice.
  - OpenGL renderer (`eframe`/`glow`) with a 24-bit depth buffer: textured `.wld` brush polygons with `mex_width`/`mex_height` UV tiling, directional + ambient lighting, and frustum-culled animated `.mdl` entities placed from `placement` + `ANGLE3D` rotation, playing their default `ADAT` sequence with GPU frame interpolation.
  - First-person controls: mouse-look, `WASD`, `Shift` sprint, `Space` jump, `V`/`F1` toggle between Walk (collision + gravity) and Noclip.
  - Capsule/triangle sliding collision with gravity, floor detection, and step-up; spawn at the `PlayerMarker` entity with sector-center fallback.
  - HUD: FPS, map, player position, brush/entity/texture counts, models drawn, and movement mode.
  - `--dry-run` headless load + walk simulation, and retail-map regression tests (skipped when assets are absent).

### Changed
- All workspace crates are versioned `0.3.0`.

## [0.2.0]

### Added
- Multi-frame animated `.mdl` V010 encoder and bundle exporter (`crates/se1-import/src/mdl_anim.rs`) using a `manifest.json` + per-frame OBJ workflow that preserves animation sequences, multi-surface `usemtl` materials, collision boxes (`COLI`), and attachments.
- Zero-dependency minimal JSON parser and serializer (`crates/se1-import/src/json_mini.rs`).
- `se1-pack mdl2anim` and `se1-pack anim2mdl` CLI subcommands.
- `opencityscape-studio` `.mdl` inspector animation sequence selector, **Play**/**Pause** playback, sequence frame scrubbing, **Export Animated Bundle...**, and **Replace from Anim Manifest...**.
- Vanilla animated `.mdl` round-trip integration test (`crates/se1-import/tests/vanilla_anim_roundtrip.rs`, skips cleanly when local retail `.gro` archives are absent).

### Fixed
- V010 `.mdl` encoder defaults: set `mip_flags = 0x3` (patches and attached models visible) and `off_color_mask = 0x8000_0000` (surfaces visible by default).
- Multi-surface `usemtl` grouping and material preservation during `.mdl` export and re-encoding.

### Documentation
- Clarified `AMMV`, `TXVT`, `AV17` quantization bounds, `mip_flags`, `off_color_mask`, and `COLI` empirical behavior in `docs/specs/MDL-FORMAT.md`.
- Documented animated `.mdl` CLI and Studio workflows in `README.md`.

## [0.1.0]

Initial public release of **OpenCityscape**, an independent Rust tooling and modding suite for *Carnivores: Cityscape* (Serious Engine 1, Build 10000).

### Highlights
- **OpenCityscape Studio (`opencityscape-studio`)** — Cross-platform `eframe`/`egui` GUI modding suite:
  - Browse and filter assets (`All`, `.tex`, `.mdl`, `.wld`, `Staged`) across `Carnivores_CS_1_00.gro`, `Carnivores_CS_Sound.gro`, and loose files.
  - **`.tex` inspector**: mip0 RGBA preview over a checkerboard, metadata inspection, **Export PNG**, and **Replace from PNG** (encodes v4 `.tex` and stages in memory).
  - **`.mdl` inspector**: interactive orbit/zoom preview, animation frame scrubber, metadata inspection, **Export OBJ**, and **Replace from Static OBJ** (encodes V010 `.mdl` and stages in memory).
  - **`.wld` inspector**: read-only summary statistics and searchable entity class table.
  - **Non-destructive mod export**: exports staged replacements into an override `.gro` archive without modifying retail game files on disk.
- **Format Library & CLI Tools (`se1-import`)**:
  - Decoders and encoders for `.tex` (v3/v4), `.mdl` (V007–V010), `.wld` (Build 10000), and `.gro` override archives.
  - `se1-pack`: batch CLI for `png2tex`, `obj2mdl`, and `pack-gro`.
  - `se1-validate`: validates `.tex`, `.mdl`, and `.wld` assets to EOF.
- **Format Documentation (`docs/specs/`)**:
  - Format specifications for `.tex`, `.mdl`, and `.wld`, with GPL-2.0 provenance tracked in `docs/specs/PROVENANCE.md`.

### Downloads
Each archive contains `opencityscape-studio`, `se1-pack`, `README.md`, and `LICENSE`. No Rust toolchain is required.
- **Windows (`x86_64`):** `opencityscape-studio-v0.1.0-windows-x86_64.zip`
- **Linux (`x86_64`):** `opencityscape-studio-v0.1.0-linux-x86_64.tar.gz`
