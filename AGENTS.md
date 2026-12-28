Read before doing anything:
- `README.md`: project overview, pre-built binaries, build/test commands, and modding workflow.
- `docs/Cityscape-Revival-TECH-DESIGN.md`: technical design and architecture.
- `docs/M0-GRO-INSPECTOR-REPORT.md`: empirical inventory of retail `.gro` archives and format versions.
- `docs/specs/` (`TEX-FORMAT.md`, `MDL-FORMAT.md`, `WLD-FORMAT.md`, `PROVENANCE.md`): Serious Engine 1 (Build 10000) format specs and GPL-2.0 provenance log.
- `todo/` (gitignored): optional local task notes when present.

Quick map:
- `crates/se1-import/` — Independent Rust Serious Engine 1 (Build 10000) decoders/encoders (`.tex`, `.mdl`, `.wld`, `.gro`) and CLI binaries (`se1-validate`, `se1-pack`).
- `crates/opencityscape-studio/` — Cross-platform `eframe`/`egui` GUI modding suite (`opencityscape-studio`).
- `tools/gro-inspector/` — PKZIP `.gro` and loose-asset inspector plus Python oracle (`oracle_gro_inspector.py`).
- `docs/` — Technical design, M0 report, and format specs (`docs/specs/`).
- `.github/workflows/release.yml` — GitHub Actions workflow building and publishing standalone Linux and Windows release archives.
- `source/` — Gitignored local reference directory (retail game files, upstream `serious-engine-gpl` clone). Never commit anything under `source/`.

# Provenance & Legal Rules
1. Never disassemble, decompile, or inspect retail `.exe` or `.dll` binaries.
2. Format specs under `docs/specs/` are derived from `Croteam-official/Serious-Engine` (GPL-2.0) and empirical archive inspection; record consulted files and line ranges in `docs/specs/PROVENANCE.md`. Do not copy verbatim GPL code into MIT-licensed crates.
3. Never modify retail game files on disk; distribute mods as non-destructive override `.gro` archives.

# Code Quality
1. Prioritize maintainability, clarity, modularity, and correctness.
2. Prefer small, focused modules with clearly defined responsibilities.
3. Aim for approximately 600–800 lines maximum per source file where practical.
4. This is a guideline, not a hard limit. Larger files are acceptable when splitting would reduce maintainability.
5. Avoid unnecessary abstractions, duplicated logic, speculative features, and overly complex solutions.
6. Follow existing architectural conventions before introducing new patterns.
7. Refactor large modules when relevant to the task, rather than performing unrelated rewrites.
8. Keep changes focused and reviewable.

# Writing Standards
1. Use professional, conventional developer documentation.
2. Avoid phrases such as "owner requested," "owner's notes," "the owner," or similar third-person references to the maintainer.
3. Describe changes, requirements, findings, and decisions directly.
4. AI involvement is already acknowledged by the project. Do not repeatedly emphasize or justify AI contributions.

# Sensitive Information / Security
1. Never commit credentials, API keys, tokens, passwords, or retail game assets.
2. Avoid including IP addresses, MAC addresses, serial numbers, machine identifiers, personal paths, or other unnecessary identifying information in documentation.
   a. Ensure generated logs and diagnostic output are ignored by Git (`*.logs`).
   b. Store local reference files and working notes inside gitignored directories (`source/`, `dev/`, `todo/`).
3. When recording important findings, retain only the technical details necessary to explain the issue and its resolution.
4. Sanitize logs and diagnostic output before adding excerpts to tracked documentation.
5. Follow the project's provenance and asset-handling requirements.
6. Do not commit private working notes or locally owned game assets.
7. Do not bypass security checks to complete a commit.

# Workflow
1. Understand: Identify the requirements, affected systems, and relevant documentation.
2. Investigate: Inspect existing code and format specs before changing anything.
   a. Identify regression tests to add so bugs or format drift are caught in the future.
3. Implement: Make focused, maintainable changes consistent with the architecture.
4. Validate: Run `cargo test --workspace` and `cargo build --release -p opencityscape-studio -p se1-import --bin opencityscape-studio --bin se1-pack`, plus any targeted checks relevant to the change.
5. Report: Summarize the implementation, validation results, and any unresolved issues or unverified platforms.

# Releasing
Finish changes, validate locally, push the commit, and verify CI (or a `workflow_dispatch` dry run of `.github/workflows/release.yml`) before creating and pushing a `v*.*.*` tag. `.github/workflows/release.yml` builds Linux and Windows archives, generates `SHA256SUMS.txt`, and publishes the GitHub Release on `refs/tags/v*`. Never create a release tag before checks have passed on that commit.

# Before Pushing
1. Run `gitleaks` if installed; if anything sensitive is found, resolve or escalate immediately.
2. Ensure no retail assets or files under `source/`, `dev/`, or `todo/` are staged.
3. For a release: draft/review the release notes before pushing the tag.
