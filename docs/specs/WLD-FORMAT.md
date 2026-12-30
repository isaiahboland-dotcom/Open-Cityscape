# `.wld` Binary World Format Specification (Serious Engine 1, Build 10000)

This document specifies the binary layout of Serious Engine 1 world files (`.wld`), focusing on **Build 10000** (`_SE_BUILD_MAJOR == 10000`, `WORLDSTATEVERSION == 9`, `BRUSH_VERSION == 14`, `BSCV == 3`, `BPOV == 4`). Relevant historical version branches accepted by the loader are noted inline. All multi-byte integers and IEEE-754 floating-point values are **little-endian**.

---

## 1. Primitive Stream Encodings

All `.wld` records are composed from the following primitives:

| Primitive | Type | Endianness | Bytes | Condition | Meaning |
| --- | --- | --- | --- | --- | --- |
| Chunk tag | 4 ASCII bytes | raw byte order | 4 | Always | Four-character identifier (e.g., `BUIV`, `WRLD`, `WLIF`, `DTRS`, `DPOS`, `DICT`, `DEND`, `BRAR`, `BR3D`, `BRMP`, `BSC `, `VTXs`, `PLNs`, `EDGs`, `BPOs`, `BSP0`, `BSPE`, `PSLS`, `PSLE`, `EOAR`, `TRAR`, `EOTA`, `WSTA`, `NFID`, `BGVW`, `BRDP`, `BDRO`, `VWPS`, `TBPS`, `ENs2`, `ENT4`, `PART`, `PRPS`, `LIGH`, `ENOR`, `ESL2`, `ESLE`, `WEND`). Not null-terminated. |
| Signed 32-bit integer | `i32` (`INDEX`, `SLONG`, `BOOL`) | little-endian | 4 | Always | Counts, versions, indices, byte sizes, booleans (`0`/`1`), timestamps/flags where signed. |
| Unsigned 32-bit integer | `u32` (`ULONG`, `COLOR`) | little-endian | 4 | Always | Bitflags, entity IDs, packed `0xRRGGBBAA` colors, packed property ID+type words. |
| Signed 8-bit / Unsigned 8-bit | `i8` / `u8` (`SBYTE` / `UBYTE`) | raw | 1 | Always | Polygon surface properties, blend modes, texture scroll/flags, shadow mask bytes. |
| Signed 16-bit / Unsigned 16-bit | `i16` / `u16` (`SWORD` / `UWORD`) | little-endian | 2 | Always | Sound last sample values, pretender distance. |
| IEEE-754 single float | `f32` (`FLOAT`, `ANGLE`, `TIME`, `RANGE`) | little-endian | 4 | Always | Distances, angles (degrees), durations (seconds), mapping entries. |
| IEEE-754 double float | `f64` (`DOUBLE`) | little-endian | 8 | Always | High-precision brush vertices, planes, and BSP split planes. |
| Length-prefixed string | `i32` + `u8[len]` | LE count | `4 + len` | Always | Byte length `len >= 0` followed by `len` raw bytes without trailing NUL. |
| Translatable string | `"DTRS"` + string | raw tag, LE count | `8 + len` | Where noted | 4-byte ASCII tag `DTRS` immediately before a length-prefixed string. |
| Filename (dictionary **off**) | `"DFNM"` + string | raw tag, LE count | `8 + len` | Dictionary mode ≠ `ENABLED` | 4-byte ASCII tag `DFNM` followed by a length-prefixed string. |
| Filename (dictionary **on**) | `i32` | little-endian | 4 | Dictionary mode == `ENABLED` | Zero-based index into the active filename dictionary table. |
| `FLOAT3D` | `f32[3]` | little-endian | 12 | Always | `(x, y, z)` vector. |
| `ANGLE3D` | `f32[3]` | little-endian | 12 | Always | `(heading, pitch, bank)` in degrees. |
| `CPlacement3D` | `FLOAT3D` + `ANGLE3D` | little-endian | 24 | Always | Position `(x, y, z)` followed by orientation `(h, p, b)`. |
| `FLOATplane3D` | `FLOAT3D` + `f32` | little-endian | 16 | Always | Unit normal `(nx, ny, nz)` and signed plane distance `d`. |
| `FLOATaabbox3D` | `FLOAT3D` + `FLOAT3D` | little-endian | 24 | Always | Axis-aligned bounding box: `min(x,y,z)`, `max(x,y,z)`. |
| `FLOATmatrix3D` | `f32[9]` | little-endian | 36 | Always | 3×3 row-major rotation matrix. |
| `FLOATquat3D` | `f32[4]` | little-endian | 16 | Always | Quaternion `(w, x, y, z)`. |
| `DOUBLE3D` | `f64[3]` | little-endian | 24 | Always | High-precision `(x, y, z)` vertex. |
| `DOUBLEplane3D` | `DOUBLE3D` + `f64` | little-endian | 32 | Always | High-precision normal `(nx, ny, nz)` and signed distance `d`. |

Sources: `Sources/Engine/Base/Types.h:27-35,123`, `Sources/Engine/Base/CTString.cpp:308-329`, `Sources/Engine/Base/FileName.cpp:196-243`, `Sources/Engine/Math/Placement.h:29-33`, `Sources/Engine/Math/Placement.cpp:25-35`, `Sources/Engine/Math/Plane.h:27-32`, `Sources/Engine/Math/Quaternion.h:28-31`, `Sources/Engine/Math/AABBox.h:29`.

---

## 2. Filename Dictionary Mechanism (`DIMP`, `DPOS`, `DICT`, `DEND`)

Both the brush section and the world-state section wrap their payloads in an independent **filename dictionary** scope. Inside an active dictionary scope, every serialized `CTFileName` is written as a 4-byte `i32` index rather than `"DFNM"` + length-prefixed string.

### 2.1 Dictionary Begin (`DictionaryReadBegin_t`)

1. If the next 4 bytes equal `"DIMP"` (dictionary import — used when saving/loading split state files, not typical in standalone `.wld` files):
   | Field | Type | Endianness | Bytes | Meaning |
   | --- | --- | --- | --- | --- |
   | Tag | 4 ASCII bytes | raw | 4 | `DIMP` |
   | `import_filename` | filename (raw `DFNM`) | raw tag, LE count | `8 + len` | Source file containing base dictionary. |
   | `import_offset` | `i32` | little-endian | 4 | Byte offset in `import_filename` of its `DICT` chunk. |
   The imported entries are loaded first as indices `0 .. N-1`.
2. If the next 4 bytes do **not** equal `"DPOS"`, dictionary mode remains **off** (`DM_NONE`).
3. Otherwise read `DPOS`:
   | Field | Type | Endianness | Bytes | Meaning |
   | --- | --- | --- | --- | --- |
   | Tag | 4 ASCII bytes | raw | 4 | `DPOS` |
   | `dict_offset` | `i32` | little-endian | 4 | Absolute file offset from byte 0 to the `DICT` chunk for this scope. |
4. Save current stream cursor `resume_pos`, seek to `dict_offset`, read the `DICT` block (Section 2.2), record `dict_end_pos` (immediately after `DEND`), seek back to `resume_pos`, and switch dictionary mode to **`DM_ENABLED`**.

### 2.2 Dictionary Table (`DICT` ... `DEND`)

Located at `dict_offset`. While reading this block, dictionary mode is temporarily `DM_PROCESSING` (so filenames inside `DICT` use the `"DFNM"` + length-prefixed string encoding, never indices):

| Field | Type | Endianness | Bytes | Meaning |
| --- | --- | --- | --- | --- |
| Tag | 4 ASCII bytes | raw | 4 | `DICT` |
| `count` | `i32` | little-endian | 4 | Number of new filename entries appended to the dictionary. |
| `entries[count]` | filename (raw `DFNM`) | raw tag, LE count | variable | Each entry is `"DFNM"` + `i32(len)` + `u8[len]`. |
| End tag | 4 ASCII bytes | raw | 4 | `DEND` |

### 2.3 Dictionary End (`DictionaryReadEnd_t`)

When the scoped section finishes reading:
- If dictionary mode is `DM_ENABLED`, seek directly to `dict_end_pos` (skipping over the already-parsed `DICT ... DEND` block), clear the dictionary table, and reset dictionary mode to `DM_NONE`.

**Rule summary for `CTFileName` decoding:**
- Inside `DICT ... DEND`, or outside any `DPOS` scope: expect `"DFNM"` + `i32(len)` + `u8[len]`.
- Inside a `DPOS` scope (between `DictionaryReadBegin_t` and `DictionaryReadEnd_t`): read `i32(index)` and look up `dictionary[index]`.
- Note: `CTString` and `CTFileNameNoDep` **never** use the dictionary; they are always `i32(len)` + `u8[len]`.

Sources: `Sources/Engine/Base/Stream.cpp:620-795`, `Sources/Engine/Base/FileName.cpp:196-243`.

---

## 3. Top-Level File Layout

A Build 10000 `.wld` file has the exact top-level sequence:

| Order | Tag / Field | Type / Section | Condition | Meaning |
| --- | --- | --- | --- | --- |
| 1 | `BUIV` + `build_major` | 4-byte tag + `i32` | Optional for pre-`BUIV` files; **required = `10000`** in Build 10000 | Engine build version header. If `current < saved`, load fails. If `current > saved`, loader triggers reinit/resave. |
| 2 | `WRLD` | 4-byte tag | Always | Start of world payload. |
| 3 | World Info (`WLIF`) | Section 4 | Optional (see §4) | Brush-section copy of world name, spawn flags, description, and optional `SSM3` mission metadata extension. |
| 4 | Brush Dictionary Begin | Section 2.1 (`DPOS`) | Optional | Activates filename dictionary for brush/terrain textures. |
| 5 | Brush Archive (`BRAR` ... `EOAR`) | Section 5 | Always | All 3D brushes, mips, sectors, geometry, shadow maps, BSP trees, and portal-sector links. |
| 6 | Terrain Archive (`TRAR` ... `EOTA`) | Section 9 | If next tag == `TRAR` | Optional terrain archive (empty count `0` if unused). |
| 7 | Brush Dictionary End | Section 2.3 | If step 4 had `DPOS` | Seeks past brush `DICT ... DEND`. |
| 8 | State Dictionary Begin | Section 2.1 (`DPOS`) | Optional | Activates filename dictionary for entities, `.ecl` classes, models, textures, sounds. |
| 9 | World State (`WSTA`) | Section 6 | Always | Version `i32` (`9` for Build 10000), metadata, entities, entity order, entity-sector links. |
| 10 | State Dictionary End | Section 2.3 | If step 8 had `DPOS` | Seeks past state `DICT ... DEND`. |
| 11 | `WEND` | 4-byte tag | Always | End of world payload (EOF immediately follows). |

Notice how the standard Build 10000 prefix is:
`BUIV` (4) + `10000` (`i32`, 4) + `WRLD` (4) + `WLIF` (4) + `DTRS` (4) ...

Sources: `Sources/Engine/Network/Network.cpp:2249-2299`, `Sources/Engine/CurrentVersion.h:17-18`, `Sources/Engine/World/WorldIO.cpp:50-190,224-280`.

---

## 4. World Info Chunk (`WLIF`)

Read twice in a Build 10000 file: once at the start of the brush section (`maybe_description = FALSE`) and once inside `WSTA` (`maybe_description = TRUE`).

If the next 4 bytes equal `"WLIF"`:

| Field | Type | Endianness | Bytes | Condition | Meaning |
| --- | --- | --- | --- | --- | --- |
| Tag | 4 ASCII bytes | raw | 4 | Always | `WLIF` |
| Translation marker | 4 ASCII bytes | raw | 4 | If next tag == `DTRS` | `DTRS` (consumed and discarded). |
| `world_name` | string | LE count | `4 + len` | Always | Display name of the world. |
| `spawn_flags` | `u32` | little-endian | 4 | Always | World-level spawn flags bitmask. |
| `description` | string | LE count | `4 + len` | Always | World description text. |
| `SSM3` mission block | `SSM3` sub-chunk | — | variable | Optional (if next tag == `SSM3`) | Carnivores: Cityscape mission metadata extension (see §4.1). |

If the next 4 bytes are **not** `"WLIF"` and `maybe_description == TRUE` (older format): read only a single length-prefixed `description` string.

### 4.1 Optional `SSM3` Mission Metadata Extension (Cityscape)

> **Note:** `SSM3` (`0x53534D33`) is **not** present in upstream GPL-2.0 Serious Engine 1.10. It is a **Carnivores: Cityscape (Sunstorm) extension empirically observed in `.wld` data files**, appended to the end of both the top-level `WLIF` (before brush `DPOS`) and the `WSTA` `WLIF` (before `background_color`).

| Field | Type | Endianness | Bytes | Condition | Meaning |
| --- | --- | --- | --- | --- | --- |
| Tag | 4 ASCII bytes | raw | 4 | Always | `SSM3` |
| `mission_count` | `i32` | little-endian | 4 | Always | Number of mission entries following (`1` in DM maps, `8` in campaign maps). |
| `missions[mission_count]` | Mission entry | — | variable | `mission_count > 0` | Repeated `mission_count` times (see below). |

Each mission entry:

| Field | Type | Endianness | Bytes | Condition | Meaning |
| --- | --- | --- | --- | --- | --- |
| `title` | `CTString` | LE count | `4 + len` | Always | Mission title. |
| `faction` | `i32` | little-endian | 4 | Always | Observed values: `0` (dinosaur) or `1` (human/agent). |
| `mission_order` | `i32` | little-endian | 4 | Always | Mission ordering index (`-1` in DM maps, `1..4` in campaign maps). |
| `briefing` | `CTString` | LE count | `4 + len` | Always | Mission briefing text. |
| `objective` | `CTString` | LE count | `4 + len` | Always | Short mission objective text. |
| `thumbnail` | `CTFileName` | LE / dict | variable | Always | Standard `CTFileName`: `DFNM` + `CTString` when dictionary mode is off (top-level `WLIF`), or `i32` dictionary index when dictionary mode is active (`WSTA` `WLIF`). |

Sources: `Sources/Engine/World/WorldIO.cpp:803-838` (base `WLIF`); `SSM3` empirically documented from `.wld` data files.

---

## 5. Brush Archive (`BRAR` ... `EOAR`)

Inside the brush dictionary scope (`DPOS` active):

| Field | Type | Endianness | Bytes | Condition | Meaning |
| --- | --- | --- | --- | --- | --- |
| Tag | 4 ASCII bytes | raw | 4 | Always | `BRAR` |
| `brush_count` | `i32` | little-endian | 4 | Always | Number of `CBrush3D` entries following. |
| `brushes[brush_count]` | `CBrush3D` | — | variable | `brush_count > 0` | See Section 5.1. |
| Portal-sector links | `PSLS` ... `PSLE` | — | variable | If next tag == `PSLS` | See Section 5.6. |
| End tag | 4 ASCII bytes | raw | 4 | Always | `EOAR` |

### 5.1 Brush 3D (`BR3D` ... `BREN`)

| Field | Type | Endianness | Bytes | Condition | Meaning |
| --- | --- | --- | --- | --- | --- |
| Tag | 4 ASCII bytes | raw | 4 | Always | `BR3D` |
| `brush_version` | `i32` | little-endian | 4 | Always | **14** (current/Build 10000). Version **13** is accepted via legacy mip reader. Any other value is an error. |
| `mip_count` | `i32` | little-endian | 4 | Always | Number of `CBrushMip` entries following. |
| `mips[mip_count]` | `CBrushMip` | — | variable | `mip_count > 0` | See Section 5.2. |
| End tag | 4 ASCII bytes | raw | 4 | Always | `BREN` |

### 5.2 Brush Mip (`BRMP`)

For `brush_version == 14`:

| Field | Type | Endianness | Bytes | Condition | Meaning |
| --- | --- | --- | --- | --- | --- |
| Tag | 4 ASCII bytes | raw | 4 | Optional (present in current writer) | `BRMP` |
| `max_distance` | `f32` | little-endian | 4 | Always | If `BRMP` present: maximum view distance for this mip. If absent: legacy mip factor (`100.0` maps to `1e6`, otherwise `f * 2^factor / 1024` where `f = 640 / (2 * tan(45°))`). |
| `sector_count` | `i32` | little-endian | 4 | Always | Number of `CBrushSector` entries following. |
| `sectors[sector_count]` | `CBrushSector` | — | variable | `sector_count > 0` | See Section 5.3. |

For `brush_version == 13`, `BRMP` and `max_distance` are absent; read `sector_count` and sectors directly.

### 5.3 Brush Sector (`BSC `)

| Field | Type | Endianness | Bytes | Condition | Meaning |
| --- | --- | --- | --- | --- | --- |
| Tag | 4 ASCII bytes | raw | 4 | Optional (absent = `bsc_version = 0`) | `BSC ` (note trailing space `0x20`). |
| `bsc_version` | `i32` | little-endian | 4 | If `BSC ` present | **3** (`BSCV_WITHVISFLAGS`) in Build 10000. Older: `0` (old), `1` (with name), `2` (with flags2). |
| `name` | string | LE count | `4 + len` | `bsc_version >= 1` | Sector name. |
| `color` | `u32` | little-endian | 4 | Always | Sector color (`0xRRGGBBAA`). |
| `ambient` | `u32` | little-endian | 4 | Always | Ambient light color (`0xRRGGBBAA`). |
| `flags` | `u32` | little-endian | 4 | Always | Sector flags and packed content/force/fog/haze IDs (Section 5.3.1). |
| `flags2` | `u32` | little-endian | 4 | `bsc_version >= 2` | Environment type & visibility include flag (Section 5.3.2). |
| `vis_flags` | `u32` | little-endian | 4 | `bsc_version >= 3` | Visibility tweak bitmasks (low 16: include/exclude; high 16: don't classify). |
| `VTXs` tag | 4 ASCII bytes | raw | 4 | Always | `VTXs` |
| `vertex_count` | `i32` | little-endian | 4 | Always | Number of vertices in sector. |
| `vertices[vertex_count]` | `DOUBLE3D` | little-endian | `24 * vertex_count` | Always | Brush-entity-relative `(x, y, z)` coordinates as `f64[3]`. |
| `PLNs` tag | 4 ASCII bytes | raw | 4 | Always | `PLNs` |
| `plane_count` | `i32` | little-endian | 4 | Always | Number of planes in sector. |
| `planes[plane_count]` | `DOUBLEplane3D` | little-endian | `32 * plane_count` | Always | Brush-entity-relative plane `(nx, ny, nz, d)` as `f64[4]`. |
| `EDGs` tag | 4 ASCII bytes | raw | 4 | Always | `EDGs` |
| `edge_count` | `i32` | little-endian | 4 | Always | Number of edges in sector. |
| `edges[edge_count]` | `(i32, i32)` | little-endian | `8 * edge_count` | Always | Vertex index pairs `(v0, v1)` into `vertices`. |
| `BPOs` | Polygon array | — | variable | Always | See Section 5.4. |
| `BSP0` | Sector BSP tree | — | variable | If next tag == `BSP0` | See Section 5.5. |

#### 5.3.1 Sector `flags` Bit Layout

| Bits | Mask | Name | Meaning |
| --- | --- | --- | --- |
| 0 | `0x00000001` | `BSCF_SELECTED` | Editor selection (cleared on load). |
| 1 | `0x00000002` | `BSCF_HIDDEN` | Hidden in editor. |
| 2 | `0x00000004` | `BSCF_SELECTEDFORCSG` | CSG selection (cleared on load). |
| 3 | `0x00000008` | `BSCF_OPENSECTOR` | Sector polygons face outward (detail/floating brush). |
| 4 | `0x00000010` | `BSCF_NEARTESTED` | Runtime flag. |
| 5 | `0x00000020` | `BSCF_INVISIBLE` | Active physically but not rendered. |
| 6 | `0x00000040` | `BSCF_RAYTESTED` | Runtime flag. |
| 7 | `0x00000080` | `BSCF_NEEDSCLIPPING` | Runtime flag. |
| 8..11 | `0x00000F00` | `BSCB_HAZETYPE` | 4-bit haze type index (`(flags >> 8) & 0xF`). |
| 12..15 | `0x0000F000` | `BSCB_FOGTYPE` | 4-bit fog type index (`(flags >> 12) & 0xF`). |
| 16..23 | `0x00FF0000` | `BSCB_FORCETYPE` | 8-bit force/gravity type index (`(flags >> 16) & 0xFF`). |
| 24..31 | `0xFF000000` | `BSCB_CONTENTTYPE` | 8-bit content type index (`(flags >> 24) & 0xFF`, e.g. air/water/lava). |

#### 5.3.2 Sector `flags2` Bit Layout

| Bits | Mask | Name | Meaning |
| --- | --- | --- | --- |
| 0..7 | `0x000000FF` | `BSCB2_ENVIRONMENTTYPE` | 8-bit audio environment (EAX) type index. |
| 8 | `0x00000100` | `BSCF2_VISIBILITYINCLUDE` | When set, visibility tweak mask acts as include list; otherwise exclude list. |

### 5.4 Brush Polygons (`BPOs`)

| Field | Type | Endianness | Bytes | Condition | Meaning |
| --- | --- | --- | --- | --- | --- |
| Tag | 4 ASCII bytes | raw | 4 | Always | `BPOs` |
| `bpo_version` | `i32` | little-endian | 4 | Always | **4** (`BPOV_TRIANGLES`) in Build 10000. Supported range: `1..4` (`1`: hypertextures, `2`: multitexturing, `3`: fake portal flag, `4`: triangles). |
| `polygon_count` | `i32` | little-endian | 4 | Always | Number of polygons following. |

Repeated `polygon_count` times (for `bpo_version >= 2`):

| Field | Type | Endianness | Bytes | Condition | Meaning |
| --- | --- | --- | --- | --- | --- |
| `plane_index` | `i32` | little-endian | 4 | Always | Index into sector `planes`. |
| `color` | `u32` | little-endian | 4 | Always | Polygon base color (`0xRRGGBBAA`). |
| `flags` | `u32` | little-endian | 4 | Always | Polygon flags (Section 5.4.1). |
| `textures[3]` | `CBrushPolygonTexture[3]` | — | variable | Always | Three texture layers (Section 5.4.2). |
| `properties` | `CBrushPolygonProperties` | — | 8 | Always | Packed 8-byte surface properties (Section 5.4.3). |
| `poly_edge_count` | `i32` | little-endian | 4 | Always | Number of directed edge references. |
| `poly_edges[poly_edge_count]` | `u32` | little-endian | `4 * poly_edge_count` | Always | Edge index in low 31 bits (`e & 0x7FFFFFFF`); reverse flag in bit 31 (`(e & 0x80000000) != 0`). |
| `tri_vert_count` | `i32` | little-endian | 4 | `bpo_version >= 4` | Number of vertex references in triangulation array. |
| `tri_verts[tri_vert_count]` | `i32` | little-endian | `4 * tri_vert_count` | `bpo_version >= 4` | Indices into sector `vertices`. |
| `tri_elem_count` | `i32` | little-endian | 4 | `bpo_version >= 4` | Number of triangle indices (multiple of 3). |
| `tri_elems[tri_elem_count]` | `i32` | little-endian | `4 * tri_elem_count` | `bpo_version >= 4` | Indices into `tri_verts` (not directly into sector `vertices`). |
| `shadow_map` | `CBrushShadowMap` | — | variable | Always | See Section 5.4.4. |
| `shadow_color` | `u32` | little-endian | 4 | Always | Polygon shadow tint color (`0xRRGGBBAA`). |

*(Legacy `bpo_version == 1`: reads `texture` filename, `hyper_texture` filename, `color`, `flags`, old `CMappingDefinition` (`f32` rotation, `f32` offset U, `f32` offset V), `properties`, edges, shadow map, and a 1-byte dummy shadow anim index instead of `shadow_color`.)*

#### 5.4.1 Polygon `flags` Bit Layout

| Bit | Mask | Name | Meaning |
| --- | --- | --- | --- |
| 0..2 | `0x00000007` | `OPOF_*` | Legacy object-polygon flags (if `bpo_version < 3`, `OPOF_PORTAL` is copied to `BPOF_PORTAL`). |
| 3 | `0x00000008` | `BPOF_DOUBLESIDED` | Renderable from both sides. |
| 4 | `0x00000010` | `BPOF_SHOOTTHRU` | Ray-casts pass through even if not passable. |
| 5 | `0x00000020` | `BPOF_TRANSPARENT` | Alpha-tested with z-write. |
| 6 | `0x00000040` | `BPOF_RENDERASPORTAL` | Internal render flag. |
| 7 | `0x00000080` | `BPOF_STAIRS` | Part of a staircase. |
| 8 | `0x00000100` | `BPOF_SELECTED` | Editor selection (cleared on load). |
| 9 | `0x00000200` | `BPOF_SELECTEDFORCSG` | CSG selection (cleared on load). |
| 10 | `0x00000400` | `BPOF_WASPORTAL` | Was portal before CSG. |
| 11 | `0x00000800` | `BPOF_PASSABLE` | Not a physical barrier. |
| 12 | `0x00001000` | `BPOF_DOESNOTCASTSHADOW` | Transparent to light rays. |
| 13 | `0x00002000` | `BPOF_WASBRUSHPOLYGON` | Existed prior to CSG. |
| 14 | `0x00004000` | `BPOF_FULLBRIGHT` | Unlit (ignores shadows/lightmap). |
| 15 | `0x00008000` | `BPOF_TRANSLUCENT` | Translucent portal. |
| 16 | `0x00010000` | `BPOF_HASDIRECTIONALLIGHT` | Accepts directional lights. |
| 17 | `0x00020000` | `BPOF_INVISIBLE` | Ignored during rendering. |
| 18 | `0x00040000` | `BPOF_DARKCORNERS` | Expands shadow map by 1-pixel border for dark corners. |
| 19 | `0x00080000` | `BPOF_RENDERTRANSLUCENT` | Internal render flag. |
| 20 | `0x00100000` | `BPOF_NOPLANEDIFFUSION` | Ignores plane normal in lighting. |
| 21 | `0x00200000` | `BPOF_DETAILPOLYGON` | Excluded from visibility determination. |
| 22 | `0x00400000` | `BPOF_PORTAL` | Behaves as visibility portal. |
| 23 | `0x00800000` | `BPOF_ACCURATESHADOWS` | Per-mip shadow calculation. |
| 24 | `0x01000000` | `BPOF_HASDIRECTIONALAMBIENT` | Accepts directional ambient. |
| 25 | `0x02000000` | `BPOF_MARKEDLAYER` | Internal lightmap build flag. |
| 26 | `0x04000000` | `BPOF_DYNAMICLIGHTSONLY` | Only dynamic lights in shadow map. |
| 27 | `0x08000000` | `BPOF_DOESNOTRECEIVESHADOW` | Has lightmap but receives no shadows. |
| 28 | `0x10000000` | `BPOF_NODYNAMICLIGHTS` | Dynamic lights ignored. |
| 29 | `0x20000000` | `BPOF_INVALIDTRIANGLES` | Triangulation failed / invalid. |
| 30 | `0x40000000` | `BPOF_OCCLUDER` | Occluder polygon. |
| 31 | `0x80000000` | `BPOF_MARKED_FOR_USE` | Internal triangulation flag. |

#### 5.4.2 Polygon Texture Layer (`CBrushPolygonTexture`)

Each polygon stores 3 texture layers (index 0 = base, 1 = detail/hyper, 2 = overlay/blend):

| Field | Type | Endianness | Bytes | Meaning |
| --- | --- | --- | --- | --- |
| `texture_file` | filename | dict `i32` (4) or `DFNM` | 4 (dict) | Path to `.tex` file (empty string = unbound layer). |
| `md_fUoS` | `f32` | little-endian | 4 | U-axis component along default plane S-axis. |
| `md_fUoT` | `f32` | little-endian | 4 | U-axis component along default plane T-axis. |
| `md_fVoS` | `f32` | little-endian | 4 | V-axis component along default plane S-axis. |
| `md_fVoT` | `f32` | little-endian | 4 | V-axis component along default plane T-axis. |
| `md_fUOffset` | `f32` | little-endian | 4 | U offset (in meters / texture units). |
| `md_fVOffset` | `f32` | little-endian | 4 | V offset (in meters / texture units). |
| `scroll` | `u8` | raw | 1 | Texture scroll preset index. |
| `blend` | `u8` | raw | 1 | Blend mode: `0` = Opaque, `1` = Shade, `2` = Blend, `3` = Add. |
| `tex_flags` | `u8` | raw | 1 | `0x01` ClampU, `0x02` ClampV, `0x04` Discardable, `0x08` AfterShadow, `0x10` Reflection. |
| `dummy` | `u8` | raw | 1 | Alignment padding. |
| `tex_color` | `u32` | little-endian | 4 | Constant tint color and alpha (`0xRRGGBBAA`). |

#### 5.4.3 Polygon Properties (`CBrushPolygonProperties`, 8 bytes)

| Field | Type | Endianness | Bytes | Meaning |
| --- | --- | --- | --- | --- |
| `surface_type` | `u8` | raw | 1 | Game surface material ID. |
| `illumination_type` | `u8` | raw | 1 | Polygon illumination ID (`0` = none). |
| `shadow_blend` | `u8` | raw | 1 | Shadow map blend mode (`0..3`, same as §5.4.2). |
| `mirror_type` | `u8` | raw | 1 | Mirror/warp portal ID. |
| `gradient_type` | `u8` | raw | 1 | Gradient shadow type. |
| `shadow_cluster_size` | `i8` | raw | 1 | Cluster size exponent: `size = (2^val) * 0.5 m`. |
| `pretender_distance` | `u16` | little-endian | 2 | Distance for pretender switching (meters). |

#### 5.4.4 Shadow Map (`CBrushShadowMap`)

| Field | Type | Endianness | Bytes | Condition | Meaning |
| --- | --- | --- | --- | --- | --- |
| Header tag | 4 ASCII bytes | raw | 4 | Always | `LSHM` (layered shadow map; legacy `CTSM` also exists). |
| `sm_flags` | `u32` | little-endian | 4 | Always | Shadow map runtime flags. |
| `first_mip_level` | `i32` | little-endian | 4 | Always | Finest mip level index. |
| `mex_offset_x` | `i32` | little-endian | 4 | Always | U origin offset in mexels. |
| `mex_offset_y` | `i32` | little-endian | 4 | Always | V origin offset in mexels. |
| `mex_width` | `i32` | little-endian | 4 | Always | Shadow map width in mexels. |
| `mex_height` | `i32` | little-endian | 4 | Always | Shadow map height in mexels. |
| Layer chunk tag | 4 ASCII bytes | raw | 4 | Optional | `SHAL` (current), `SHLA`, or `SHLY` (legacy). |

For **`SHAL`** (current in Build 10000):

| Field | Type | Endianness | Bytes | Condition | Meaning |
| --- | --- | --- | --- | --- | --- |
| `version` | `i32` | little-endian | 4 | Always | Must be `1`. |
| `poly_size_u` | `i32` | little-endian | 4 | Always | Polygon shadow map width in pixels. |
| `poly_size_v` | `i32` | little-endian | 4 | Always | Polygon shadow map height in pixels. |
| `layer_count` | `i32` | little-endian | 4 | Always | Number of shadow layers following. |

Repeated `layer_count` times:

| Field | Type | Endianness | Bytes | Condition | Meaning |
| --- | --- | --- | --- | --- | --- |
| `layer_flags` | `u32` | little-endian | 4 | Always | `0x01` Calculated, `0x02` Rectangle, `0x04` AllDark, `0x08` AllLight. |
| `size_in_pixels` | `i32` | little-endian | 4 | Always | Bit count of mask (0 if uncalculated / constant). |
| `mask_bits` | `u8[(size_in_pixels + 7) / 8]` | raw | ceil(N/8) | `size_in_pixels != 0` | 1-bit-per-pixel lit mask (LSB first within each byte). |
| `min_u`, `min_v` | `i32[2]` | little-endian | 8 | Always | Top-left pixel offset of affected rectangle. |
| `size_u`, `size_v` | `i32[2]` | little-endian | 8 | Always | Width/height of affected rectangle in pixels. |

*(For `SHLA`: omits `version`; `mask_size` is raw byte count to skip. For `SHLY`: omits `version` and `poly_size_u/v`; if `BSLF_RECTANGLE` set, reads byte-counted mask and rectangle, otherwise skips byte-counted mask.)*

### 5.5 Sector BSP Tree (`BSP0` ... `BSPE`)

| Field | Type | Endianness | Bytes | Meaning |
| --- | --- | --- | --- | --- |
| Tag | 4 ASCII bytes | raw | 4 | `BSP0` |
| `version` | `i32` | little-endian | 4 | Must be `1`. |
| `byte_size` | `i32` | little-endian | 4 | Size of serialized node payload (`4 + node_count * 48` on 32-bit x86). |
| `node_count` | `i32` | little-endian | 4 | Number of `BSPNode<DOUBLE, 3>` records. Node 0 is root. |
| `nodes[node_count]` | Node record | — | `48 * node_count` | See below. |
| End tag | 4 ASCII bytes | raw | 4 | `BSPE` |

Each node record (48 bytes on disk):

| Field | Type | Endianness | Bytes | Meaning |
| --- | --- | --- | --- | --- |
| `split_plane` | `DOUBLEplane3D` | little-endian | 32 | `(nx, ny, nz, d)` as `f64[4]`. |
| `location` | `i32` | little-endian | 4 | `0` = Illegal, `1` = Inside leaf, `2` = Outside leaf, `3` = Branch. |
| `front_index` | `i32` | little-endian | 4 | Child node index in front (`-1` = null). |
| `back_index` | `i32` | little-endian | 4 | Child node index behind (`-1` = null). |
| `plane_tag` | `u32` | little-endian | 4 | Optional plane tag (`0xFFFFFFFF` = untagged). |

### 5.6 Portal-Sector Links (`PSLS` ... `PSLE`)

Optional chunk immediately before `EOAR`. Sector and polygon indices are assigned globally in depth-first traversal order (`brush → mip → sector → polygon`).

| Field | Type | Endianness | Bytes | Meaning |
| --- | --- | --- | --- | --- |
| Tag | 4 ASCII bytes | raw | 4 | `PSLS` |
| `version` | `i32` | little-endian | 4 | Must be `1`. |
| `chunk_size` | `i32` | little-endian | 4 | Byte length of all records up to and including the `-1` sentinel. |
| Records | repeated | — | `chunk_size` | Loop: read `i32(sector_idx)`. If `-1`, stop. Else read `i32(link_count)` and `i32[link_count]` global polygon indices. |
| End tag | 4 ASCII bytes | raw | 4 | `PSLE` |

Sources: `Sources/Engine/Brushes/BrushArchive.cpp:250-325,460-504`, `Sources/Engine/Brushes/BrushIO.cpp:32-632`, `Sources/Engine/Brushes/Brush.h:158-560`, `Sources/Engine/Brushes/BrushShadows.cpp:190-360`, `Sources/Engine/Graphics/ShadowMap.cpp:376-425`, `Sources/Engine/Templates/BSP.cpp:1201-1255`, `Sources/Engine/Templates/BSP_internal.h:27-32,141-148`.

---

## 6. World State Section (`WSTA`)

Inside the state dictionary scope (`DPOS` active):

| Field | Type | Endianness | Bytes | Condition | Meaning |
| --- | --- | --- | --- | --- | --- |
| Tag | 4 ASCII bytes | raw | 4 | Always | `WSTA` |
| `state_version` | `i32` | little-endian | 4 | Always | **9** (`WORLDSTATEVERSION_NOCLASSCONTAINER`) in Build 10000. Versions `8` (multitexturing) and `7` (shadows per mip) are legacy branches. |

For **`state_version == 9`** (Build 10000):

| Order | Chunk / Field | Type | Bytes | Condition | Meaning |
| --- | --- | --- | --- | --- | --- |
| 1 | World Info (`WLIF`) | Section 4 | variable | Always | Name, spawn flags, description (`maybe_description = TRUE`). |
| 2 | `background_color` | `u32` | 4 | Always | World sky/background clear color (`0xRRGGBBAA`). |
| 3 | `NFID` + `next_entity_id` | tag + `u32` | 8 | If next tag == `NFID` | Next free unique entity ID counter (defaults to `1` if absent). |
| 4 | `BGVW` + `bg_viewer_id` | tag + `i32` | 8 | Always | Background viewer entity ID (or index if `ENTs`), `-1` if none. |
| 5 | `BRDP` + backdrop params | tag + 3 strings + `f32[12]` | variable | Always | Up/Front/Right backdrop filenames (as `CTString`, **not** dict) followed by 12 floats: `upW, upL, upCX, upCZ, ftW, ftH, ftCX, ftCY, rtL, rtH, rtCZ, rtCY`. |
| 6 | `BDRO` + `backdrop_object` | tag + string | variable | Always | Backdrop model filename (as `CTString`). |
| 7 | `VWPS` + `focus` + `target_dist` | tag + `CPlacement3D` + `f32` | 32 | Always | Editor camera focus placement and target distance. |
| 8 | `TBPS` + `thumb_focus` + `thumb_dist` | tag + `CPlacement3D` + `f32` | 32 | If next tag == `TBPS` | Editor thumbnail camera focus placement and target distance. |
| 9 | `ENs2` (or `ENTs`) | Entity table | variable | Always | Pass 1: entity headers (ID, class `.ecl`, placement). Pass 2: full serialized entities (Section 7). |
| 10 | `ENOR` + `order_count` + `u32[order_count]` | tag + `i32` + array | `8 + 4*N` | If next tag == `ENOR` | Canonical ordering of non-deleted entity IDs. |
| 11 | `ESL2` ... `ESLE` | Entity-sector links | variable | If next tag == `ESL2` | Same framing as `PSLS` (tag, `i32` version = 1, `i32` chunk_size, loop of `i32 sector_idx` / `-1` + `i32 count` + `u32[count]` entity IDs, `ESLE`). |

Sources: `Sources/Engine/World/WorldIO.cpp:32-35,224-280,550-710`, `Sources/Engine/Brushes/BrushArchive.cpp:325-390`.

---

## 7. Entities (`ENs2` / `ENT4` / `PRPS`)

### 7.1 Pass 1: Entity Header Table (`ENs2` / `ENTs`)

| Field | Type | Endianness | Bytes | Condition | Meaning |
| --- | --- | --- | --- | --- | --- |
| Tag | 4 ASCII bytes | raw | 4 | Always | `ENs2` (read entities by ID; Build 10000) or `ENTs` (read by 0-based index). |
| `entity_count` | `i32` | little-endian | 4 | Always | Total number of entities (including deleted). |

Repeated `entity_count` times:

| Field | Type | Endianness | Bytes | Condition | Meaning |
| --- | --- | --- | --- | --- | --- |
| `entity_id` | `u32` | little-endian | 4 | Only if `ENs2` | Unique persistent entity ID. |
| `class_file` | filename | dict `i32` (4) | 4 (dict) | Always | Path to entity class `.ecl` file (e.g., `Classes\WorldBase.ecl`). |
| `placement` | `CPlacement3D` | little-endian | 24 | Always | World-space position `(x,y,z)` and orientation `(h,p,b)`. |

### 7.2 Pass 2: Entity Body (`ENT4` — Self-Sized)

Immediately after Pass 1, each entity body appears in the exact same order. In Build 10000, every entity begins with `ENT4` and records the byte length `data_size` of all remaining bytes for that entity (including `PRPS`, `LIGH`, and any subclass trailers such as `CLiveEntity`, `CRationalEntity`, or game-DLL overrides):

| Field | Type | Endianness | Bytes | Condition | Meaning |
| --- | --- | --- | --- | --- | --- |
| Tag | 4 ASCII bytes | raw | 4 | Always | `ENT4` (legacy: `ENT3`, `ENT2`, or untagged v1). |
| `entity_id` | `u32` | little-endian | 4 | `ENT4` only | Matches header `entity_id`. |
| `data_size` | `i32` | little-endian | 4 | `ENT4` only | Byte count from immediately after `data_size` to the end of this entity's record (including subclass trailers). |
| `render_type` | `u32` | little-endian | 4 | Always | See Section 7.2.1. |
| `physics_flags` | `u32` | little-endian | 4 | Always | `EPF_*` physics bitflags. |
| `collision_flags` | `u32` | little-endian | 4 | Always | `ECF_*` collision groups (is: 0..9, test: 10..19, pass: 20..29, ignore brushes: 30, ignore models: 31). |
| `spawn_flags` | `u32` | little-endian | 4 | `ENT2`+ | Difficulty (bits 0..4) and game mode (bits 16..19). |
| `flags` | `u32` | little-endian | 4 | Always | `ENF_*` entity flags (Section 7.2.2). |
| `rotation` | `FLOATmatrix3D` | little-endian | 36 | `ENT3`+ | Precomputed 3×3 rotation matrix (row-major `f32[9]`). |
| Attachment payload | depends on `render_type` | — | variable | See §7.2.1 | Brush index, terrain index, `CModelObject`, or `CModelInstance`. |
| Parent link | `PART` + `i32` + `CPlacement3D` | — | 32 | If next tag == `PART` | Parent entity ID (`ENs2`) or index (`ENTs`) + relative placement. |
| Properties | `PRPS` | — | variable | Always | See Section 7.3. |
| Light source | `LIGH` | — | variable | If next tag == `LIGH` | `i32(layer_count)` followed by `layer_count` tuples of `i32[5]`: `(brush_idx, mip_idx, sector_idx, poly_idx, layer_idx)`. |
| Subclass trailer | opaque/class-specific | — | remainder of `data_size` | Class-dependent | `CLiveEntity`: `f32(health)`. `CRationalEntity`: `f32(timer)` + `i32(state_count)` + `i32[state_count]`. Game-DLL subclasses may append more. **Use `data_size` to advance accurately to the next entity.** |

#### 7.2.1 `CEntity::RenderType` Enum

| Value | Name | Payload immediately following `rotation` |
| --- | --- | --- |
| 1 | `RT_ILLEGAL` | none |
| 2 | `RT_NONE` | none |
| 3 | `RT_MODEL` | `CModelObject` (Section 7.4) |
| 4 | `RT_BRUSH` | `i32` brush index into `BRAR` |
| 5 | `RT_EDITORMODEL` | `CModelObject` (Section 7.4) |
| 7 | `RT_VOID` | none |
| 8 | `RT_FIELDBRUSH` | `i32` brush index into `BRAR` |
| 9 | `RT_SKAMODEL` | `CModelInstance` (SKA) |
| 10 | `RT_SKAEDITORMODEL` | `CModelInstance` (SKA) |
| 11 | `RT_TERRAIN` | `i32` terrain index into `TRAR` |

#### 7.2.2 Key `ENF_*` Entity Flags

| Bit | Mask | Name | Meaning |
| --- | --- | --- | --- |
| 1 | `0x00000002` | `ENF_ZONING` | Zoning brush defining spatial sectors. |
| 2 | `0x00000004` | `ENF_DELETED` | Entity is deleted (kept in `ENs2` array but omitted from `ENOR`). |
| 3 | `0x00000008` | `ENF_ALIVE` | Living entity. |
| 6 | `0x00000040` | `ENF_SEETHROUGH` | Rays see through. |
| 8 | `0x00000100` | `ENF_CLUSTERSHADOWS` | Model casts cluster shadows. |
| 9 | `0x00000200` | `ENF_BACKGROUND` | Background brush or model. |
| 12 | `0x00001000` | `ENF_INVISIBLE` | Invisible to AI. |
| 13 | `0x00002000` | `ENF_DYNAMICSHADOWS` | Moving brush updating shadows. |
| 21 | `0x00200000` | `ENF_HIDDEN` | Hidden in editor. |

### 7.3 Generic Typed Properties (`PRPS`)

| Field | Type | Endianness | Bytes | Meaning |
| --- | --- | --- | --- | --- |
| Tag | 4 ASCII bytes | raw | 4 | `PRPS` |
| `prop_count` | `i32` | little-endian | 4 | Number of property entries following. |

Each property entry begins with a packed 32-bit identifier `id_and_type` (`u32`, little-endian):
- `prop_type = id_and_type & 0x000000FF` (`CEntityProperty::PropertyType`)
- `prop_id   = id_and_type >> 8` (class-specific numeric ID)

#### 7.3.1 Complete `CEntityProperty::PropertyType` Wire Encoding Table

| Value | Name | Wire Encoding | Bytes | Dict Mode? |
| --- | --- | --- | --- | --- |
| 1 | `EPT_ENUM` | `i32` | 4 | No |
| 2 | `EPT_BOOL` | `i32` (`0`/`1`) | 4 | No |
| 3 | `EPT_FLOAT` | `f32` | 4 | No |
| 4 | `EPT_COLOR` | `u32` (`0xRRGGBBAA`) | 4 | No |
| 5 | `EPT_STRING` | `i32(len)` + `u8[len]` | `4 + len` | No |
| 6 | `EPT_RANGE` | `f32` | 4 | No |
| 7 | `EPT_ENTITYPTR` | `i32` entity ID (`-1` = null) | 4 | No |
| 8 | `EPT_FILENAME` | `CTFileName` | 4 (dict) or `8 + len` | **Yes** |
| 9 | `EPT_INDEX` | `i32` | 4 | No |
| 10 | `EPT_ANIMATION` | `i32` | 4 | No |
| 11 | `EPT_ILLUMINATIONTYPE` | `i32` | 4 | No |
| 12 | `EPT_FLOATAABBOX3D` | `f32[6]` (`min`, `max`) | 24 | No |
| 13 | `EPT_ANGLE` | `f32` (stored as 4-byte slot; reader uses `INDEX`!) | 4 | No |
| 14 | `EPT_FLOAT3D` | `f32[3]` | 12 | No |
| 15 | `EPT_ANGLE3D` | `f32[3]` | 12 | No |
| 16 | `EPT_FLOATplane3D` | `f32[4]` (`nx, ny, nz, d`) | 16 | No |
| 17 | `EPT_MODELOBJECT` | `CModelObject` (Section 7.4) | variable | **Yes** (filenames) |
| 18 | `EPT_PLACEMENT3D` | `CPlacement3D` (`f32[6]`) | 24 | No |
| 19 | `EPT_ANIMOBJECT` | `CTFileName` + `CAnimObject` (Section 7.4) | variable | **Yes** (filename) |
| 20 | `EPT_FILENAMENODEP` | `i32(len)` + `u8[len]` | `4 + len` | No |
| 21 | `EPT_SOUNDOBJECT` | `CSoundObject` (Section 7.4) | variable | **Yes** (filename) |
| 22 | `EPT_STRINGTRANS` | `"DTRS"` + `i32(len)` + `u8[len]` | `8 + len` | No |
| 23 | `EPT_FLOATQUAT3D` | `f32[4]` (`w, x, y, z`) | 16 | No |
| 24 | `EPT_FLOATMATRIX3D` | `f32[9]` (row-major) | 36 | No |
| 25 | `EPT_FLAGS` | `u32` | 4 | No |
| 26 | `EPT_MODELINSTANCE` | `CModelInstance` (SKA) | variable | **Yes** (filenames) |
| 9998 | `EPT_PARENT` | Editor-only pseudo-type (not serialized in `PRPS`). | — | — |
| 9999 | `EPT_SPAWNFLAGS` | Editor-only pseudo-type (not serialized in `PRPS`). | — | — |

> **Implementation note:** In the GPL reference engine's `CEntity::ReadProperties_t`, `EPT_PLACEMENT3D` (18) was omitted from the unknown-property skip switch, even though it is handled in both `WriteProperties_t` and the known-property branch. A standalone reader skipping unknown properties must consume 24 bytes for type `18`. Also note that `EPT_ANGLE` (13) is serialized as a raw 4-byte `i32`/`f32` slot (same width on little-endian x86).

### 7.4 Embedded Object Encodings

- **`CAnimObject`**:
  - If next tag == `"ANOB"`: `"ANOB"` (4) + `f32(tm_anim_start)` + `i32(current_anim)` + `i32(last_anim)` + `u32(flags)` = 20 bytes.
  - Otherwise: `f32(tm_anim_start)` + `i32(current_anim)` = 8 bytes.
- **`CTextureObject`** (via `ReadTextureObject_t`): `CTFileName` + `CAnimObject`.
- **`CModelObject`** (via `ReadModelObject_t`):
  1. `CTFileName` (`.mdl` path).
  2. `CAnimObject`.
  3. If next tag == `"MODT"`: `"MODT"` (4) + `u32(blend_color)`.
  4. `u32(patch_mask)` + `FLOAT3D(stretch)` (12) + `u32(color_mask)`.
  5. If next tag == `"MTEX"`: `"MTEX"` (4) + 4 × `CTextureObject` (`diffuse`, `bump`, `reflection`, `specular`). Otherwise: 1 × `CTextureObject` (`diffuse`).
  6. If next tag == `"ATCH"`: `"ATCH"` (4) + `i32(count)` + `count` × (`i32(position_idx)` + `CPlacement3D(rel)` + recursive `CModelObject`).
- **`CSoundObject`**:
  - `CTFileName` + `i32(dropped_out)` + `i32(flags)` + `f32(left_vol)` + `f32(right_vol)` + `i32(left_filter)` + `i32(right_filter)` + `f32(pitch_shift)` + `f32(phase_shift)` + `f32(delay)` + `f32(delayed)` + `f32(last_left_vol)` + `f32(last_right_vol)` + `i16(last_left_sample)` + `i16(last_right_sample)` + `f32(left_offset)` + `f32(right_offset)` + `f32(offset_delta)` + `f32(falloff)` + `f32(hotspot)` + `f32(max_vol)` + `f32(pitch)` (80 bytes after filename).

Sources: `Sources/Engine/Entities/Entity.h:61-190`, `Sources/Engine/Entities/Entity.cpp:3272-3395,3659-3665,3758-3778`, `Sources/Engine/Entities/EntityProperties.h:60-100`, `Sources/Engine/Entities/EntityProperties.cpp:95-408`, `Sources/Engine/Base/ReplaceFile.cpp:186-330,865-936`, `Sources/Engine/Base/Anim.cpp:1092-1117`, `Sources/Engine/Models/Model.cpp:1877-1902`, `Sources/Engine/Sound/SoundObject.cpp:626-665`, `Sources/Engine/Sound/SoundObject.h:40-85`, `Sources/Engine/Light/LightSource.cpp:69-125`.

---

## 8. Geometry Reconstruction Formulas (Pseudocode)

### 8.1 Brush-Relative to World-Space Vertex Transform

Each brush (`CBrush3D`) is owned by an entity whose `render_type` is `RT_BRUSH` (4) or `RT_FIELDBRUSH` (8). That entity stores both `placement.pl_PositionVector` and the precomputed 3×3 row-major rotation matrix `en_mRotation`:

```
v_world.x = m[0]*v_rel.x + m[1]*v_rel.y + m[2]*v_rel.z + pos.x
v_world.y = m[3]*v_rel.x + m[4]*v_rel.y + m[5]*v_rel.z + pos.y
v_world.z = m[6]*v_rel.x + m[7]*v_rel.y + m[8]*v_rel.z + pos.z
```

For polygon plane normals, rotate by the same matrix without translation: `n_world = en_mRotation * n_rel`.

### 8.2 Reconstructing Ordered Polygon Vertex Loops from Edges

Each polygon stores `poly_edges[k]` referencing sector `edges[e_idx]` with reversal bit `rev = (poly_edges[k] & 0x80000000) != 0`:

```
for each raw_edge in polygon.poly_edges:
    edge_idx = raw_edge & 0x7FFFFFFF
    reverse  = (raw_edge & 0x80000000) != 0
    edge     = sector.edges[edge_idx]
    v_start  = edge.v1 if reverse else edge.v0
    v_end    = edge.v0 if reverse else edge.v1
    emit directed segment (v_start -> v_end)
```

In valid brushes, consecutive directed segments chain around the outer boundary (and any inner holes) so `prev.v_end == next.v_start`. When `bpo_version >= 4`, the pre-triangulated mesh can be used directly:

```
for i in range(0, polygon.tri_elem_count, 3):
    a = sector.vertices[polygon.tri_verts[polygon.tri_elems[i + 0]]]
    b = sector.vertices[polygon.tri_verts[polygon.tri_elems[i + 1]]]
    c = sector.vertices[polygon.tri_verts[polygon.tri_elems[i + 2]]]
    emit triangle (a, b, c)
```

### 8.3 Brush Polygon UV Coordinate Formula

Given a brush-relative vertex `v_rel`, the polygon's brush-relative plane `(n, d)`, and a texture layer's `CMappingDefinition`:

```
// 1. Default plane mapping vectors (s, t)
v_o = n * d
if abs(n.y) > 0.5:
    v_u = normalize(cross((1, 0, 0), n))
else:
    v_u = normalize(cross((0, 1, 0), n))
v_v = cross(v_u, n)

// 2. Project vertex onto default (s, t) basis
diff = v_rel - v_o
s = dot(v_u, diff)
t = dot(v_v, diff)

// 3. Apply mapping definition (output in normalized texture coordinates; multiply by 1024 for mexels)
u = s * md_fUoS + t * md_fUoT + md_fUOffset
v = s * md_fVoS + t * md_fVoT + md_fVOffset
```

Sources: `Sources/Engine/Brushes/Brush.cpp:206-243`, `Sources/Engine/Brushes/Brush.h:119-145`, `Sources/Engine/Math/TextureMapping.cpp:27-46,216-227`.

### 8.4 `ANGLE3D` to `FLOATmatrix3D` Rotation Matrix

Given an entity's `ANGLE3D` `(heading, pitch, bank)` in degrees, convert each angle to radians (`h`, `p`, `b`) and compute the row-major 3×3 rotation matrix `FLOATmatrix3D`:

```
ch, sh = cos(h), sin(h)
cp, sp = cos(p), sin(p)
cb, sb = cos(b), sin(b)
m = [
  ch*cb + sh*sp*sb,  -ch*sb + sh*sp*cb,  sh*cp,
  cp*sb,              cp*cb,             -sp,
 -sh*cb + ch*sp*sb,   sh*sb + ch*sp*cb,  ch*cp
]
```

This formula was empirically verified with `0.000000` maximum absolute error against all 15 vanilla Build 10000.3 `.wld` maps.

---

## 9. Terrain Archive (`TRAR` ... `EOTA`, Optional)

If the chunk tag immediately following `EOAR` (still inside the brush dictionary scope) equals `"TRAR"`:

| Field | Type | Endianness | Bytes | Meaning |
| --- | --- | --- | --- | --- |
| Tag | 4 ASCII bytes | raw | 4 | `TRAR` |
| `terrain_count` | `i32` | little-endian | 4 | Number of `CTerrain` entries (each framed by `TERR` ... `TREN`, containing `TRHM`/`THEN`, optional `TRSM`/`TSEN` and `TREM`/`TEEN`, and `TRLR`/`TLEN`). |
| End tag | 4 ASCII bytes | raw | 4 | `EOTA` |

Sources: `Sources/Engine/Terrain/TerrainArchive.cpp:36-75`, `Sources/Engine/Terrain/Terrain.cpp:1855-1939`.

---

## 10. Empirical Build 10000.3 Audit Summary

All 15 vanilla Build 10000.3 `.wld` maps—10 deathmatch maps (`DM_01_CS.wld`–`DM_10_W.wld`) and 5 campaign maps (`_1_wilderness.wld`–`_5_Slums.wld`)—were audited and parse cleanly to EOF with zero errors.

| Item | Observed Value / Status |
| --- | --- |
| `BUIV` build major | `10000` in all 15 maps |
| `WSTA` version | `9` in all 15 maps |
| `DTRS` marker | Present on both brush `WLIF` and state `WLIF` in all 15 maps |
| `SSM3` mission count | `1` for deathmatch maps; `8` for campaign maps |
| `TRAR` terrain archive | Absent in all 15 maps (`terrain_count = 0`) |
| `NFID` | Present in all 15 maps |
| `TBPS` | Present in all 15 maps |
| `ENs2` + `ENT4` | Present in all 15 maps |
| `ENOR` | Present in all 15 maps |
| `ESL2` ... `ESLE` | Present in all 15 maps |
| `WEND` at EOF | Present in all 15 maps |
| Brush `DICT` entry count | `21..145` |
| State `DICT` entry count | `54..317` |
| Entity count (`ENs2`) | `222..8102` |
| `ANGLE3D` → `FLOATmatrix3D` max error | `0.000000` across all 15 maps |
| `BR3D` version | `14` in all 15 maps |
| `BRMP` chunk tag | Present on 100% of mips (`5..906` mips per map) |
| `BSC ` version | `3` in all 15 maps (`14..1374` sectors per map) |
| `BPOs` version | `4` in all 15 maps (`493..15743` polygons, `618..39890` triangles) |
| `LSHM` + `SHAL` v1 | Present on 100% of polygons (`0..52312` shadow layers) |
| `BSP0 ... BSPE` v1 | Present on 100% of sectors (`354..14643` nodes) |
| `PSLS ... PSLE` v1 | Present in all 15 maps (`51..127464` links) |

### 10.1 Per-Map Empirical `BRAR ... EOAR` Summary

| Map | Brushes | Mips | Sectors | Vertices | Planes | Edges | Polygons | Triangles | BSP Nodes | Shadow Layers | PSLS Links |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `DM_01_CS.wld` | 139 | 139 | 248 | 3,732 | 1,902 | 5,529 | 2,311 | 6,464 | 2,007 | 5,273 | 980 |
| `DM_02_AQ.wld` | 180 | 180 | 341 | 5,721 | 3,213 | 8,964 | 3,536 | 10,129 | 2,969 | 14,130 | 525 |
| `DM_03_AQ.wld` | 99 | 99 | 174 | 2,990 | 1,578 | 4,427 | 1,755 | 5,236 | 1,908 | 9,181 | 458 |
| `DM_04_SW.wld` | 35 | 35 | 207 | 4,397 | 2,071 | 6,983 | 2,936 | 7,937 | 3,033 | 6,005 | 634 |
| `DM_05_S.wld` | 256 | 256 | 329 | 4,464 | 2,767 | 6,789 | 3,065 | 7,612 | 1,268 | 6,771 | 222 |
| `DM_06_S.wld` | 104 | 104 | 127 | 1,569 | 1,022 | 2,392 | 1,078 | 2,630 | 392 | 2,056 | 82 |
| `DM_07_S.wld` | 76 | 76 | 113 | 1,756 | 1,018 | 2,605 | 1,089 | 3,060 | 434 | 986 | 104 |
| `DM_08_S.wld` | 111 | 111 | 166 | 2,714 | 1,705 | 4,286 | 2,049 | 4,760 | 1,016 | 2,326 | 182 |
| `DM_09_W.wld` | 5 | 5 | 14 | 337 | 444 | 887 | 578 | 618 | 1,793 | 0 | 137 |
| `DM_10_W.wld` | 33 | 33 | 48 | 654 | 386 | 1,046 | 493 | 1,112 | 354 | 586 | 51 |
| `_1_wilderness.wld` | 523 | 524 | 885 | 14,920 | 8,627 | 24,255 | 11,023 | 26,221 | 14,643 | 25,927 | 10,751 |
| `_2_CityScape.wld` | 905 | 906 | 1,374 | 22,339 | 12,745 | 34,760 | 15,247 | 39,232 | 12,555 | 52,312 | 28,160 |
| `_3_Aqueducts.wld` | 500 | 500 | 834 | 13,528 | 7,540 | 20,782 | 8,393 | 23,705 | 7,602 | 27,626 | 3,312 |
| `_4_Subway.wld` | 515 | 515 | 1,168 | 22,224 | 11,034 | 36,059 | 15,743 | 39,890 | 12,342 | 20,149 | 127,464 |
| `_5_Slums.wld` | 587 | 588 | 788 | 10,718 | 6,365 | 16,062 | 7,163 | 18,280 | 3,473 | 12,924 | 626 |

---

## 11. Lossless Round-Trip Editing Strategy

To guarantee that edited `.wld` files remain valid for Build 10000.3 without regenerating engine-internal spatial data:

- **Structurally parsed and re-serialized (`BRAR ... EOAR`):** `BRAR`, `BR3D`, `BRMP`, `BSC `, `VTXs`, `PLNs`, `EDGs`, `BPOs` (plane index, colors, flags, 3 texture layers, 8-byte surface properties, directed edges, triangulation arrays, shadow color), `LSHM`/`SHAL` headers and layer metadata, `BSP0`/`BSPE` node records, and `PSLS`/`PSLE` link tables.
- **Preserved verbatim inside structured records:** `SHAL`/`SHLA`/`SHLY` shadow layer bitmask byte arrays (`mask_data`), `BSP0` node records, and `PSLS` link tables (no BSP or shadowmap recomputation on write).
- **Brush texture swapping:** Update both `brush_dict_entries` and matching polygon `textures[k].texture_file` references so `DictBuilder` preserves original brush dictionary indices and indices remain consistent on re-serialization.
- **World state (`WSTA`) re-serialization:** Re-serialize `WSTA` in full with recalculated `DPOS`/`DICT`/`DEND` byte offsets, preserving the original state dictionary index ordering and appending new filenames only when introduced by edits.
- **Opaque parameter and trailer preservation:** Preserve unrecognized subclass tail bytes after the decoded `CLiveEntity`/`CRationalEntity` prefix verbatim inside `extra_bytes` (or raw bytes if prefix validation fails), recalculating `ENT4.data_size` on write. All 21 fields of the `CSoundObject` 80-byte parameter block are decoded and re-encoded losslessly.
- **Deferred to future releases:** Full CSG/BSP authoring, shadowmap/lightmap baking, non-empty `TRAR` terrain archives, and decoding of `MENT`/`AINV`/`AISO` subclass tail sub-chunks inside `ENT4` trailers.

### 10.2 Empirical `ENT4` Trailer & `CSoundObject` Audit Summary

Audited across all 15 vanilla Build 10000.3 `.wld` maps (30,720 total entities, 10,221 non-empty `ENT4` trailers, and 7,714 `CSoundObject` 80-byte parameter blocks):

#### `ENT4` Subclass Trailers (10,221 non-empty records)

100.0% of non-empty trailers match the `CLiveEntity` + `CRationalEntity` prefix with zero non-finite floats, zero negative zeros, and zero invalid `state_count` values:

| Offset | Type | Field | Observed Values / Range |
| --- | --- | --- | --- |
| `0..4` | `f32` | `health` | `[-1.0, 20000.0]` (`-1.0..300.0` props, `-1.0..500.0` moving brushes, `500.0..20000.0` destroyable arch, `0.0..1000.0` soldiers) |
| `4..8` | `f32` | `timer` | `[-1.0, 10.0]` (commonly `-1.0`, `0.05`, `0.10`, `0.50`, `10.0`) |
| `8..12` | `i32` | `state_count` | `{0, 1, 2}` |
| `12..12+4*N` | `i32[N]` | `state_stack` | State stack indices (`N = state_count`) |
| `12+4*N..end` | `u8[]` | `extra_bytes` | Verbatim subclass tail (`0`, `16`, `24`, or `52` bytes) |

Observed `extra_bytes` tail signatures (preserved verbatim for lossless round-trip):

| Tail Length | Count | Leading Tag Sequence | Representative Entity Classes |
| ---: | ---: | --- | --- |
| `0` | 8,316 | *(none)* | Static/logic/holder/trigger/watcher/player helper classes |
| `16` | 946 | `MENT` + 12 bytes | Movable/item/particle/destroyable brush classes |
| `24` | 654 | `MENT` (16B) + `AINV` + 4B | Ambient animal, NPC, and dinosaur actor classes |
| `52` | 305 | `MENT` (16B) + `AINV` (8B) + `AISO` + 24B | Soldier actor class |

#### `CSoundObject` 80-Byte Parameter Blocks (7,714 records)

100.0% of blocks decoded cleanly with zero non-finite floats and zero negative zeros:

| Field | Offset | Type | Observed Range / Value |
| --- | ---: | --- | --- |
| `dropped_out` | `0..4` | `i32` | `0` (all 7,714) |
| `flags` | `4..8` | `i32` | `0x00000000` (all 7,714) |
| `left_vol` | `8..12` | `f32` | `1.0` |
| `right_vol` | `12..16` | `f32` | `1.0` |
| `left_filter` | `16..20` | `i32` | `32767` |
| `right_filter` | `20..24` | `i32` | `32767` |
| `pitch_shift` | `24..28` | `f32` | `1.0` |
| `phase_shift` | `28..32` | `f32` | `0.0` |
| `delay` | `32..36` | `f32` | `0.0` |
| `delayed` | `36..40` | `f32` | `0.0` |
| `last_left_vol` | `40..44` | `f32` | `1.0` |
| `last_right_vol` | `44..48` | `f32` | `1.0` |
| `last_left_sample` | `48..50` | `i16` | `0` |
| `last_right_sample` | `50..52` | `i16` | `0` |
| `left_offset` | `52..56` | `f32` | `0.0` |
| `right_offset` | `56..60` | `f32` | `0.0` |
| `offset_delta` | `60..64` | `f32` | `0.0` |
| `falloff` | `64..68` | `f32` | `[0.0, 25.0]` |
| `hotspot` | `68..72` | `f32` | `[0.0, 2.0]` |
| `max_vol` | `72..76` | `f32` | `[0.0, 1.0]` |
| `pitch` | `76..80` | `f32` | `1.0` |
