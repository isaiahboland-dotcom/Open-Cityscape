# M0 `gro-inspector` Report — Carnivores: Cityscape (Release 1.0)

**Date:** 2026-12-28
**Scope:** M0 asset and archive forensics from the retail disc image (`DATA1.CAB` extracted locally under gitignored `source/installed/`). No retail `.exe` or `.dll` binaries were disassembled, searched, or inspected.

---

## 1. Key Findings & Corrections to Tech Design

1. **`.gro` container format is PKZIP, not a raw zlib stream.**
   - Both `Carnivores_CS_1_00.gro` and `Carnivores_CS_Sound.gro` begin with the standard PKZIP local file header (`50 4b 03 04`).
   - `tools/gro-inspector/src/main.rs` and `tools/gro-inspector/oracle_gro_inspector.py` were rewritten to read PKZIP archives (via the Rust `zip` crate and Python stdlib `zipfile`), verify per-entry CRC32 by full decompression read, and scan loose `.wld`/`.mdl`/`.tex`/`.ecl`/`.ini` files and directories.
   - Both tools produce byte-for-byte identical JSON output on synthetic ZIP/loose fixtures and on the real `Carnivores_CS_1_00.gro` archive.

2. **Engine build version:**
   - `Main.log` reports **`SeriousEngine Build: 10000.3`** (internal project name `Carni3`).
   - All 15 loose `.wld` files carry `BUIV` = `10000` (`0x00002710`, little-endian `u32`).
   - All three `.gms` files (`Carni3.gms`, `SeriousSam.gms`, `WorldEditor.gms`, 709 bytes each) share header **`GAMEV012`**.

3. **All `.gro` archives pass full CRC32 verification (100%):**
   - `Carnivores_CS_1_00.gro` (131,558,728 bytes): **2,386 / 2,386** file entries passed decompression + CRC32 (0 errors, 0 nested `.gro` archives).
   - `Carnivores_CS_Sound.gro` (153,658,112 bytes): **317 / 317** file entries passed decompression + CRC32 (0 errors).

4. **All 15 `.wld` maps are loose files inside `DATA1.CAB` (not inside `.gro`).**
   - 5 campaign maps: `_1_wilderness.wld` (8.5 MB), `_2_CityScape.wld` (13.8 MB), `_3_Aqueducts.wld` (6.9 MB), `_4_Subway.wld` (10.0 MB), `_5_Slums.wld` (6.9 MB).
   - 10 deathmatch maps: `DM_01_CS.wld` through `DM_10_W.wld` (0.65 MB – 2.64 MB).

---

## 2. Archive Extension Inventory

### `Carnivores_CS_1_00.gro` (2,386 files)

| Extension | Count | Notes |
| --- | ---: | --- |
| `.tex` | 1,423 | Texture files (`TVER`) |
| `.mdl` | 371 | Classic Serious Engine models (`MDAT`) |
| `.ini` | 282 | All 282 start with `WTEX` (model/texture metadata) |
| `.ecl` | 110 | Entity class descriptors (`Package: TFNM Bin\Entities.dll`) |
| `.tbn` | 85 | Thumbnails |
| `.txt` | 41 | Text assets |
| `.ani` | 16 | Model animation scripts |
| `.tga` | 16 | Uncompressed/image textures |
| `.amc` | 8 | Animation/motion files |
| `.h` | 8 | Header definitions |
| `.map` | 8 | Mapping/layout metadata |
| `.fnt` | 7 | Bitmap fonts |
| `.wav` | 7 | Sound effects |
| `.scr` | 3 | Scripts |
| `.des` | 1 | Description file |

### `Carnivores_CS_Sound.gro` (317 files)

| Extension | Count |
| --- | ---: |
| `.wav` | 303 |
| `.mp3` | 14 |

### Loose assets in `source/installed/` (71 files matching `.wld`/`.mdl`/`.tex`/`.ini`)

| Extension | Count |
| --- | ---: |
| `.ini` | 41 |
| `.wld` | 15 |
| `.tex` | 13 |
| `.mdl` | 2 |

---

## 3. Format Version Breakdown (`.tex`, `.mdl`, `.wld`)

### `.tex` (1,423 in `.gro` + 13 loose = 1,436 total)

All `.tex` files begin with `TVER` + little-endian `u32` version + `TDAT`.

| Header | Version (`u32` LE) | `.gro` count | Loose count |
| --- | ---: | ---: | ---: |
| `TVER` ... `TDAT` | `3` | 9 | 0 |
| `TVER` ... `TDAT` | `4` | 1,414 | 13 |

### `.mdl` (371 in `.gro` + 2 loose = 373 total)

All `.mdl` files begin with `MDAT` followed by ASCII version tag `V007`–`V010`.

| Prefix | `.gro` count | Loose count | Notes |
| --- | ---: | ---: | --- |
| `MDAT` `V010` | 358 | 2 | Majority format (next 4 bytes vary: flags/count; includes 1 `V010` + `'0'`) |
| `MDAT` `V009` | 10 | 0 | Older snapshot model version |
| `MDAT` `V007` `IVTX` | 2 | 0 | Legacy model version with immediate `IVTX` chunk |
| `MDAT` `V008` | 1 | 0 | Legacy model version |

### `.wld` (15 loose)

All 15 `.wld` files begin with the identical 16-byte header sequence:

```text
BUIV  u32(10000)  WRLD  WLIF  DTRS ...
```

| Field | Value |
| --- | --- |
| Leading chunk | `BUIV` |
| Build version (`u32` LE) | `10000` (`0x00002710`) |
| Subsequent chunk tags | `WRLD`, `WLIF`, `DTRS` |

### `.ecl` (110 in `.gro`)

All 110 `.ecl` files are plain-text descriptors starting with:

```text
Package: TFNM Bin\Entities.dll
Class: <ClassName>
```

---

## 4. Engine Metadata (`Main.log` & `.gms`)

- `Main.log`:
  - `SeriousEngine Build: 10000.3`
  - Project path logged during development build: `Carni3`
  - OpenGL renderer; 44100 Hz / 16-bit DirectSound
  - Note: `Main.log` references the 5 campaign maps (`01_wilderness.wld`, `02_CityScape.wld`, `03_Aqueducts.wld`, `04_Subway.wld`, `05_Slums.wld`) and `DM_01_CS.wld` (in the shipped `DATA1.CAB`, campaign maps have leading underscores `_1_`..`_5_`).
- `.gms` (`Carni3.gms`, `SeriousSam.gms`, `WorldEditor.gms`):
  - All 3 are 709 bytes and begin with `GAMEV012` followed by `u32(5)` and `"Local"`.

---

## 5. Next Gate (M0 → M0.5)

- **M0 gate status:** **PASS.** Archives are standard PKZIP with 100% CRC agreement; format versions are tightly clustered (`TVER` v3–v4, `MDAT` V007–V010 with 96% on V010, `BUIV` 10000 for all `.wld` maps).
- **Recommended next step (M0.5):**
  - Run the GPL-side spec writer (Agent A) against `Croteam-official/Serious-Engine` (v1.10) to document `.tex` v3/v4, `.mdl` V007–V010, and `.wld` (`BUIV` 10000) chunk layouts + brush/portal collision specs, noting any drift against a Serious Sam 1 baseline `.gro` if one becomes available.
