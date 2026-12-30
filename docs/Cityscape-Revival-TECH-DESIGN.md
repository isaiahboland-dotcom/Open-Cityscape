# Carnivores: Cityscape Revival — Technical Design & Roadmap

**Project:** C2RS-Hunter-Engine expansion — "two lineages, one runtime"
**Doc version:** v2 (tightened) · 2026-12-21
**v1 → v2 changelog:** M0 redesigned as a Rust CLI inspector (the C++ SE1 fork is demoted off the critical path); GPL-2.0 air-gap protocol formalized; brush/portal rendering, collision and pathfinding plan added.

**Companion artifacts (this repo `docs/` + tools):**
- `tools/gro-inspector/` — M0 Rust CLI (`Cargo.toml`, `src/main.rs`, MIT, clean-side) + stdlib Python oracle (`tools/oracle_gro_inspector.py`) + synthetic test archives (`testdata/`) for CI smoke-testing.

---

## 1. Decision summary

- **The lineage fact drives everything.** Cityscape (2002) is not an AtmosFEAR game: Sunstorm Interactive built it on a **licensed Serious Engine 1 snapshot** — a different asset lineage (`.gro`/`.mdl`/`.tex`/`.wld`) from the AtmosFEAR 2 formats (`.3DR`/`.CAR`/RES) that C2RS already speaks. "Expand C2RS to also play Cityscape" therefore means *a second content adapter + a second game mode*, not more Ice-Age-style incremental loader work.
- **Path chosen:** extend C2RS into a universal Carnivores runtime — per-lineage content adapters, shared actor/AI/weapon layer, recipes + Lua. This is the only route where "MEE assets inside Cityscape" is technically coherent: the original Cityscape binary structurally cannot load AtmosFEAR assets, so the bridge can only exist inside an engine that speaks both dialects.
- **Killed:** RE-the-binary-and-inject-Lua. There is no Cityscape mod-compat base to preserve (unlike MEE), every polish fix becomes assembly surgery, and Android is a non-starter.
- **Demoted:** compiling the GPL C++ SE1 fork (§4.1). It stays valuable — as *documentation* behind the air-gap (§5), never as a build target in the critical path.
- **M0 is now an afternoon-scale Rust inspector** that measures how far Cityscape's 2002 engine snapshot drifted from the open-sourced v1.10 *before* anyone writes a parser (§4).
- **Acknowledge the biggest new risk:** Cityscape worlds are CSG brush geometry with portals, sectors, multi-story interiors and baked lightmaps. Rendering static triangles in wgpu is easy; **collision and dino navigation in subway tunnels and street canyons are a different problem class** from open-heightmap steering (§6).

## 2. Ground truth (verified)

| Game | Year | Developer | Engine | Asset lineage |
| --- | --- | --- | --- | --- |
| Carnivores | 1998 | Action Forms | AtmosFEAR | AtmosFEAR family |
| Carnivores 2 | 1999 | Action Forms | AtmosFEAR 2 | `.3DR`/`.CAR`/RES, heightmap terrain |
| Carnivores Ice Age | 2000/01 | Action Forms | AtmosFEAR 2 | same as C2 |
| **Carnivores: Cityscape** | **2002** | **Sunstorm Interactive** (pub. Infogrames, 2002-03-26) | **licensed Serious Engine 1 snapshot** | **`.gro` (zlib) archives, `.mdl`/`.tex`/`.wld`, CSG brush worlds** |

- **Reception (why "underpolished" is the right diagnosis):** Metacritic 56; GameSpot 5.2, IGN 6.5, GameSpy 58, GameZone 6.9, PC Gamer (US) 20%, Electric Playground 6.5. Recurring complaints, in their own words: the game starts "out of nowhere" (no onboarding), bland arsenal with "terribly modeled" weapons, weak AI, and rescue missions called "a terrible, wrong, awful idea". The interesting bones: dual campaign (Agent vs. Dino), wilderness/city/subway level types, Dino-Vision, lunge; playable dinos Coelophysis, Oviraptor, Nanotyrannus, Suchomimus, Giganotosaurus; ambient Alphadon, Tapejara, Tylosaurus.
- **GPL status:** Croteam open-sourced Serious Engine 1 (2016, `Croteam-official/Serious-Engine`). Community forks (e.g. `SE1-Community/SE1-GameShell`) restate the license as **GNU GPL-2.0** and explicitly warn that *some bundled third-party code inside the repo is not GPL* — which is why the air-gap protocol in §5 includes file-level provenance tracking.
- **Ecosystem signal (Dec 2026):** the Cityscape mod scene is one active attempt — Bigdingus99's *Godzilla Rampage* total conversion (ModDB news, 2026-12-21), currently hand-unzipping `Carnivores_CS_1_00.gro` with 7-zip and fighting a mismatched Serious Editor. That is free validation of both the format facts above and the tooling gap our M4 GUI fills.

## 3. Architecture: two lineages, one runtime

```
┌──────────────────────────────────────────────────────────────────┐
│ Core (exists today in C2RS): wgpu/WGSL renderer · audio · input  │
│ platform layer (PC/Android/3DS/WiiU/OpenXR) · recipes (TOML +    │
│ SHA-256) · Lua 5.4 script API · mod manager                      │
├──────────────────────────────────────────────────────────────────┤
│ Content adapters                                                 │
│   AF2 adapter (exists)      SE1 adapter (new — §4/§5/§6)         │
│   .3DR/.CAR/RES/heightmap   .gro/.mdl/.tex/.wld brushes+portals  │
├──────────────────────────────────────────────────────────────────┤
│ Game modes (consume adapters through ONE internal scene graph)   │
│   Hunt mode (C2/IA, exists)   Cityscape mode (agent + dino)      │
├──────────────────────────────────────────────────────────────────┤
│ Shared actor/AI/weapon layer ← the MEE bridge: a MEE dino is     │
│ just an AI actor, so 20+ years of creature mods spawn inside     │
│ original Cityscape maps                                          │
└──────────────────────────────────────────────────────────────────┘
```

The adapter boundary is also the license boundary (§5): SE1-derived import code never links into the core binary.

## 4. M0 — `gro-inspector` (replaces the C++ fork)

### 4.1 Why the fork is off the critical path

- Field notes: the Croteam repo is wired for Visual Studio and the DirectX 8 SDK era; Cityscape (2002) shipped from an *older licensed snapshot* than the open-sourced v1.10, so chunk-version mismatches are the expected finding, not a bug. (I could not independently re-verify the repo build requirements from this environment — GitHub fetches timed out — so treat the VS/DX8 wiring note as field-reported; the drift hypothesis is exactly what M0 measures.)
- Days of C++ build-system archaeology buy an outcome a ~250-line Rust tool delivers in an afternoon: a version report. The fork is not dead — it is demoted to a *reference* used through the §5 air-gap, and only promoted again if M0 shows the format docs are insufficient.

### 4.2 Tool design

`gro-inspector` treats a `.gro` archive as (community-documented layout, **held as a hypothesis, not gospel**):

```
zlib stream → records of [name: NAME_LEN bytes, NUL-padded]
                         [u32 LE size][u32 LE crc][data: size bytes]
```

- **CRC32 verification is the layout sanity check.** If most records' computed CRC matches the stored CRC, the layout constants are empirically right *without ever reading GPL code* — the archive itself is the proof. If they all fail, the tool says so and dumps hex (likely `NAME_LEN` is 48/64, or packaging changed).
- Recurses into nested `.gro` entries (some retail archives nest); classifies entries by extension; for `.wld`/`.mdl`/`.tex`/`.ecl`/`.ini` dumps the leading **chunk-ID string** (e.g. community-known forms like `BWorld 017` — the tool never hardcodes these, it reports whatever prefixes exist) plus a hex dump, and aggregates a per-extension version-prefix histogram.
- `--baseline-gro` runs the same pass over a Serious Sam 1 `.gro` (from an owned copy) and prints a **drift table**: prefixes present only in Cityscape, only in baseline, or matching.

Usage:

```
gro-inspector Carnivores_CS_1_00.gro --baseline-gro SeriousSamFE_1_00.gro --json drift.json --all
```

### 4.3 Running M0 (procedure)

1. Capture the baseline: run the tool on a v1.10-era `.gro` from your own Serious Sam install (the dumps stay private; version numbers are facts, the archives are not redistributable).
2. Run on `Carnivores_CS_1_00.gro`; eyeball CRC agreement rate first (layout verdict), then the drift table.
3. Write the one-page **drift memo**: per file type — chunk IDs seen, versions seen, delta vs baseline, packaging surprises (nested gro? non-zlib?).

### 4.4 Decision gates after M0

| Finding | Action |
| --- | --- |
| Records parse, CRCs agree, versions ≈ baseline | Parser targets Cityscape's *actual* versions; go straight to M0.5 |
| Parses but versions diverge from baseline | Same as above — this is the expected "older snapshot" case; the memo lists which chunk types need Cityscape-specific handling |
| CRCs fail / no records | Try `--name-len 48/64`; if still dead, one half-day hex-forensics session; packaging may have changed → document, extend tool |
| Headers unrecognizable / exotic packaging | Fall back to plan B (§4.5) |

**Plan B (only if the import path dies):** content-first revival — Cityscape mode built from C2RS-native assets, original maps as a stretch goal. Everything else in this doc (modes, bridge, GUI, Android) is unaffected.

## 5. GPL-2.0 air-gap protocol

### 5.1 Boundary facts

- Serious Engine 1 (Croteam release) is **strict GPL-2.0**. Porting C++ reader code straight from the repo into a crate linked into C2RS pulls the whole binary under GPL copyleft.
- The repo also bundles **third-party code that is not GPL** (per the SE1-GameShell README restatement) — provenance must be tracked at file level, or the "clean" side gets silently contaminated from an unexpected direction.

### 5.2 Two-agent spec-driven pipeline

**Agent A (GPL side, "reader/spec-writer")** is the only process allowed to open the SE1 repo. Its output is a pure-Markdown binary-format spec. Paste-ready brief:

```text
You are the GPL-side spec writer for the C2RS Cityscape adapter.
Input: local clone of Croteam-official/Serious-Engine (GPL-2.0).
Task: read the serialization code for .gro, .tex, .mdl (classic),
.wld and the collision/portal modules, and produce
docs/specs/se1-formats.md containing ONLY facts: field tables
(name, offset, type, meaning), enum values, and algorithm
descriptions in prose/pseudocode. Rules:
- No verbatim code, no copy-paste of >3 consecutive identifiers.
- Every section ends with "Sources:" listing file paths + line ranges.
- For every file consulted, record its license header in
  docs/specs/PROVENANCE.md; flag anything not GPL-2.0.
```

**Agent B (clean side, "writer")** implements Rust strictly from the spec. Paste-ready brief:

```text
You are the clean-side implementer. Your only input is
docs/specs/se1-formats.md. Implement crates/se1-import in Rust.
You must NOT fetch, read, diff, or open the Serious-Engine
repository or anything derived from it. If the spec is ambiguous,
write spec-questions.md; answers come back as spec amendments
(vX.Y), never as code. Every PR lists the spec sections it
implements (traceability rule).
```

### 5.3 Containment alternative (pragmatic)

Anything GPL-derived (e.g. a quick extractor you don't want to re-derive from a spec) lives as a **standalone CLI tool**: separate repo, GPL-2.0 header, zero linkage with C2RS, communicates via files/stdout only. Process isolation sidesteps the static/dynamic-linking debate entirely. `gro-inspector` already follows this pattern in spirit — it is clean-side and contains no GPL-derived code.

### 5.4 Ledger and release audit

Maintain `docs/licenses.md` with three buckets and audit it at every release: **clean** (original C2RS code), **GPL-derived** (standalone tools only, never linked), **user-supplied** (assets, arriving via the no-files recipe system). The spec-writer's `PROVENANCE.md` feeds the ledger.

## 6. Brush/portal worlds: rendering, collision, navigation

AtmosFEAR gives C2RS open heightmap terrain and UV-32 open-field steering. SE1 gives CSG brush geometry, portals, sectors, multi-story interiors and baked lightmaps. Render the wrong problem and M1 looks trivial until M2 doesn't load.

### 6.1 Rendering

- Import brush triangles as static geometry; **merge per material** to keep draw calls sane (Android later cares a lot).
- Implement **sector/portal visibility** early — it is the indoor draw-call killer fix, and the portal graph is also the navigation substrate (§6.3).
- Baked lightmaps: import as-is first (free fidelity, the data ships in the `.tex` stream); relighting is a later option, not a dependency.

### 6.2 Collision

Brush worlds need brush/BSP collision queries (point, sphere/box sweeps, door lips, stair ramps) — a different code path from heightfield sampling. This is squarely in Agent A's spec scope (the engine's collision module), so the Rust side implements from spec, same air-gap rules.

### 6.3 Navigation (the real risk)

Open-field dino steering breaks in subway tunnels and street canyons. Options ladder — climb only as needed:

1. **Entity-derived nav (cheapest, most faithful):** SE1-classic AI commonly rides mapper-placed path-node entities. The M0/M1 dumps and the entity spec will show whether Cityscape's maps contain them. Verify exact entity class names during spec work — do not hardcode assumptions.
2. **Topology-derived nav:** portal/sector graph for coarse connectivity + walkable-floor sampling within sectors for fine placement. Medium effort, no external data.
3. **Navmesh bake** (recast-style) over floor triangles. Most work; only if 1+2 disappoint.

Flyers (Tapejara) need only the portal graph — a free early win. The **M2 gate** is a subway-junction chase testbed: a dino that tracks the player through tunnel junctions without wedging, with agent AI on the same graph (the problem is symmetric). Gate M3 spending on M2 passing.

### 6.4 Explicitly out of scope (per adapter)

No dynamic CSG, no SE1 scripting parity, no network. The adapter imports content; behavior lives in C2RS's own actor layer.

## 7. Milestones

| M | Deliverable | Gate | Rough effort |
| --- | --- | --- | --- |
| M0 | `gro-inspector` run on Cityscape + baseline; drift memo | records parse, CRC agreement high | ½–1 day (tool already built) |
| M0.5 | Tier-A specs: `.gro`/`.tex`/`.mdl` headers, `.wld` structure outline, provenance ledger | Agent B can implement without repo access | 2–4 days |
| M1 | SE1 adapter: one original city map as static geometry + lightmaps in the wgpu viewer, portal culling | map recognizable at a glance | 1–2 wks |
| M2 | Brush collision + agent mode (one weapon set, real onboarding) + subway nav testbed | tunnel-junction chase passes | 2–3 wks |
| M3 | Dino mode + MEE bridge | a MEE dino spawns and hunts in an original city map | ~2 wks |
| M4 | GUI mod manager (egui/iced in the launcher): recipe editor, conflict resolution, `.gro` import UI, share to a community recipe-index repo | the Bigdingus99 workflow runs in-GUI | ~2 wks |
| M5 | Android build (existing `android-ver` pipeline) | 30 fps on a mid-range phone | ~1 wk after M3 |

3DS: keep for Hunt mode; drop it for Cityscape mode (brush worlds + interiors will hurt at that spec).

> **Current tooling status (v0.3.0):** Build 10000 `.wld` lossless round-trip encoding (`crates/se1-import/src/wld_encode.rs`), JSON v1 export/patch (`crates/se1-import/src/wld_json.rs`), `se1-pack` subcommands (`wld2json`, `json2wld`), and the interactive `opencityscape-studio` `.wld` editor (`crates/opencityscape-studio/src/wld_inspector.rs`) are implemented and verified against all 15 vanilla maps. Full brush geometry, BSP, and shadow-map authoring remain deferred.

## 8. Risk register

| Risk | Mitigation |
| --- | --- |
| Chunk drift bigger than the baseline diff can explain | M0 memo decides parser strategy per chunk type; targeted parsers, not one mega-parser |
| GPL contamination via bundled non-GPL files | §5.2 provenance tracking + §5.4 ledger + standalone-CLI containment |
| Subway/street navigation complexity | §6.3 options ladder; M2 gate before M3 spend |
| Entity behavior unknowns (no Cityscape source) | Ghidra used only as documentation (behavior memo → spec, same air-gap rule); acceptance bar is playable-dino feel, not cycle-exactness |
| Android draw-call load in brush worlds | per-material merging + portal culling from day one (§6.1) |
| Modder tooling pain (already observed in the wild) | M4 GUI with `.gro` import; recipe-index sharing |

## 9. Community & legal notes

- Assets stay user-supplied via the no-files recipe model (hashes + sources, no redistribution). Cityscape data belongs to its rights-holder lineage (Infogrames/Atari era); version *numbers* and format *facts* are fine to publish, archives are not.
- Reach out to Bigdingus99 (ModDB) — they are modding Cityscape right now with hand tools; the M4 GUI and a working import path is exactly what their TC needs, and their notes are free format intel.
- IP posture: fan port norm = require the user's own retail copy, never bundle content; keep C2RS's own license decision explicit in the ledger.

## 10. References

- Wikipedia — Carnivores: Cityscape (developer, publisher, engine, roster, reception): https://en.wikipedia.org/wiki/Carnivores:_Cityscape
- PCGamingWiki — Sunstorm Interactive company page (Cityscape listed under Serious Engine): https://www.pcgamingwiki.com/wiki/Company:Sunstorm_Interactive
- ArchiveTeam — Serious Engine texture file (format usage incl. Cityscape): https://fileformats.archiveteam.org/index.php?title=Serious_Engine_texture_file
- Croteam-official/Serious-Engine (official GPL-2.0 release): https://github.com/Croteam-official/Serious-Engine
- SE1-Community/SE1-GameShell (GPL-2.0 restatement + non-GPL bundled-code caveat): https://github.com/SE1-Community/SE1-GameShell
- ModDB news 2026-12-21 — Bigdingus99, Cityscape TC workflow (.gro + 7-zip + Serious Editor): https://www.moddb.com/news/update-and-anouncement-20122026
- C2RS-Hunter-Engine (recipes + Lua + ports): https://github.com/isaiahboland-dotcom/C2RS-Hunter-Engine
- carnivores-cpe org (c3dit, atmosfear2-utils): https://github.com/carnivores-cpe
