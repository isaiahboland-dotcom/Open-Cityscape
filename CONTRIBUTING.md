# Contributing to OpenCityscape

Thank you for your interest in contributing to OpenCityscape. Please review the clean-room rules below before submitting any pull request or issue.

## Clean-Room & Legal Rules

OpenCityscape is an MIT-licensed clean-room project. All contributions must follow these rules without exception:

1. **No retail game assets:** Never include, commit, or attach retail *Carnivores: Cityscape* files (`.gro`, `.tex`, `.mdl`, `.wld`, audio, screenshots containing proprietary assets, etc.) in commits, pull requests, or issues.
2. **No binary reverse engineering:** Never disassemble, decompile, or inspect retail `.exe` or `.dll` binaries.
3. **No verbatim GPL-2.0 code:** Do not copy verbatim C++ code from `Croteam-official/Serious-Engine` (GPL-2.0) into the MIT-licensed Rust crates.
4. **Specs-first workflow:** All format research and changes must go through clean-room Markdown specifications under `docs/specs/` (`TEX-FORMAT.md`, `MDL-FORMAT.md`, `WLD-FORMAT.md`), with consulted upstream files and line ranges recorded in [docs/specs/PROVENANCE.md](docs/specs/PROVENANCE.md).
5. **Non-destructive modding:** Tooling must never modify retail game files on disk. Mods are distributed as override `.gro` archives.

## Development Setup

Requires a stable Rust toolchain (`rustc` / `cargo`).

1. Run the workspace test suite:

   ```bash
   cargo test --workspace
   ```

2. Build the release binaries (`opencityscape-studio` and `se1-pack`):

   ```bash
   cargo build --release -p opencityscape-studio -p se1-import --bin opencityscape-studio --bin se1-pack
   ```

3. Run OpenCityscape Studio against a local *Carnivores: Cityscape* installation without committing any game files by passing `--game-dir`:

   ```bash
   cargo run --release -p opencityscape-studio -- --game-dir /path/to/CarnivoresCityscape
   ```

If you keep local-only reference files, working notes, or logs inside the workspace, place them under `source/`, `dev/`, `todo/`, or match `*.logs`. All of these paths are listed in `.gitignore` and must never be staged.

## Pull Request Checklist

- [ ] `cargo test --workspace` passes, and new or fixed format logic includes regression tests.
- [ ] `cargo build --release -p opencityscape-studio -p se1-import --bin opencityscape-studio --bin se1-pack` builds cleanly.
- [ ] Any format specification updates are documented in `docs/specs/` and logged in `docs/specs/PROVENANCE.md`.
- [ ] No retail game assets, credentials, personal paths, or files under `source/`, `dev/`, `todo/`, or `*.logs` are staged (`git status -s`; run `gitleaks` if installed).
- [ ] Changes are focused, modular, and follow existing workspace conventions.

## Good First Areas (v0.2 Priorities)

Looking for a place to start? These areas are current priorities for v0.2:

- **Animated `.mdl` encoding:** Extend V010 `.mdl` encoding in `crates/se1-import` beyond static OBJ meshes to support multi-frame animations.
- **UI polish:** Improve usability, layout, and inspector workflows in `crates/opencityscape-studio`.
- **Windows & Linux testing:** Test pre-built release archives and local builds, file dialogs, and viewport rendering across platforms and report results.
- **Bug reports with `se1-validate` output:** Run `se1-validate` against a local archive or directory and share sanitized output (remove personal paths and never attach retail files) in a GitHub issue:

  ```bash
  cargo run --release -p se1-import --bin se1-validate -- --gro /path/to/archive.gro
  # or for loose files:
  cargo run --release -p se1-import --bin se1-validate -- --loose-dir /path/to/dir
  ```
