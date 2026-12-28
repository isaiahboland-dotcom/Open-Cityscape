# `.mdl` Binary Model Format Specification (Versions V007–V010)

This document specifies the binary layout of Serious Engine 1 model files (`.mdl`) for format versions **V007**, **V008**, **V009**, and **V010**. All multi-byte integers and IEEE-754 floating-point values are **little-endian**.

---

## 1. Primitive Types and Stream Encodings

| Primitive | Type | Endianness | Bytes | Meaning |
| --- | --- | --- | --- | --- |
| Chunk tag | 4 ASCII bytes | raw byte order | 4 | Four-character chunk identifier (e.g., `MDAT`, `V010`, `IVTX`). Not null-terminated on disk. |
| `i8` / `u8` | signed/unsigned byte | — | 1 | Compressed coordinates, normal angles/indices. |
| `i16` / `u16` | signed/unsigned 16-bit | little-endian | 2 | 16-bit compressed coordinates. |
| `i32` / `u32` | signed/unsigned 32-bit | little-endian | 4 | Counts, flags, enums, mexels, colors, indices. |
| `f32` | IEEE-754 single float | little-endian | 4 | Positions, angles, stretch, durations, zoom. |
| `vec2_f32` | `f32[2]` | little-endian | 8 | 2D float vector `(x, y)`. |
| `vec3_f32` | `f32[3]` | little-endian | 12 | 3D float vector `(x, y, z)`. |
| `angle3_f32` | `f32[3]` | little-endian | 12 | Orientation angles `(heading, pitch, banking)` in degrees. |
| `mex2` | `i32[2]` | little-endian | 8 | 2D integer texture coordinates `(u, v)` in mexels. |
| `bbox_f32` | `vec3_f32`, `vec3_f32` | little-endian | 24 | Axis-aligned bounding box `(min, max)`. |
| `placement` | `vec3_f32`, `angle3_f32` | little-endian | 24 | 3D position followed by orientation angles. |
| `color` | `u32` | little-endian | 4 | Packed `0xRRGGBBAA` (`R` = bits 31..24, `G` = 23..16, `B` = 15..8, `A` = 7..0). |
| Length-prefixed string | `i32` + `u8[len]` | LE count, raw bytes | `4 + len` | Byte length `len` followed by `len` bytes with no NUL terminator. |
| Dependency filename | `DFNM` + `i32` + `u8[len]` | raw tag, LE count | `8 + len` | 4-byte ASCII tag `DFNM` followed by a length-prefixed string. Standalone `.mdl` files do not use dictionary mode. |
| Fixed animation name | `u8[32]` | raw | 32 | Fixed-size null-terminated animation name buffer. |

### 1.1 Sized Chunk Helper Convention

Several sections use a **full sized chunk** framing:

| Field | Type | Endianness | Bytes | Meaning |
| --- | --- | --- | --- | --- |
| Chunk tag | 4 ASCII bytes | raw | 4 | Expected 4-byte identifier. |
| Payload size | `i32` | little-endian | 4 | Exact byte length of payload following (validated on read). |
| Payload | `u8[payload_size]` | per-field | `payload_size` | Fixed or array payload. |

In the tables below, such chunks are marked as **sized chunk (`TAG`)**.

Sources: `Sources/Engine/Base/Types.h:27-35`, `Sources/Engine/Base/Types.h:83-85`, `Sources/Engine/Base/Types.h:113-120`, `Sources/Engine/Base/Stream.h:42-67`, `Sources/Engine/Base/Stream.cpp:489-550`, `Sources/Engine/Base/CTString.cpp:308-329`, `Sources/Engine/Base/FileName.cpp:196-218`, `Sources/Engine/Graphics/Color.h:108-115`, `Sources/Engine/Math/Placement.h:28-31`, `Sources/Engine/Math/Placement.cpp:26-35`.

---

## 2. Version Matrix (V007–V010)

All `.mdl` files begin with `MDAT` (4 bytes) followed by a 4-byte ASCII version tag. The version determines which conditional fields are present:

| Feature / Field | V007 | V008 | V009 | V010 |
| --- | :---: | :---: | :---: | :---: |
| Saved center vector (`v_center`) | Yes | Yes | Yes | Yes |
| Multiple named collision boxes | Yes | Yes | Yes | Yes |
| Attached model positions | Yes | Yes | Yes | Yes |
| Polygonal patches & mip flags | Yes | Yes | Yes | Yes |
| Per-surface polygon & UV index lists | Yes | Yes | Yes | Yes |
| `model_flags` at **start** (before `IVTX`) | **No** (after `POSS`/mex dims) | **Yes** | **Yes** | **Yes** |
| Reflection/specularity/bump colors (global) | No | No | **Yes** | **Yes** |
| Diffuse color (global) + per-surface colors | No | No | No | **Yes** |

For reference, earlier versions V002–V006 progressively omit per-surface lists (V006), polygonal patches (V005), attached positions (V004), multiple collision boxes (V003), and saved center (V002).

Sources: `Sources/Engine/Models/Model_internal.h:26-34`, `Sources/Engine/Models/Model.cpp:1338-1404`.

---

## 3. Top-Level File Layout (Sequential Order)

Every `.mdl` V007–V010 file is read sequentially from byte `0` to EOF in the exact order below.

### 3.1 Header and Early Flags

| # | Field | Framing / Type | Endianness | Bytes | Version Condition | Meaning |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | Main tag | 4 ASCII bytes | raw | 4 | All | Must equal `MDAT`. |
| 2 | Version tag | 4 ASCII bytes | raw | 4 | All | `V007`, `V008`, `V009`, or `V010`. |
| 3 | `model_flags` | `u32` | little-endian | 4 | **V008, V009, V010 only** | Model flags bitfield (Section 4.1). |
| 4 | `vertex_count` | sized chunk `IVTX` (`i32`) | little-endian | `8 + 4` | All | Number of unique model vertices per frame. |
| 5 | `frame_count` | sized chunk `IFRM` (`i32`) | little-endian | `8 + 4` | All | Number of animation frames. |

### 3.2 Frame Vertex Array

Selected by bit 4 (`0x10`, 16-bit compression) of `model_flags` (note: in V007, `model_flags` has not been read yet and defaults to `0`, so V007 always takes the 8-bit `AFVX` branch):

| Chunk tag | Framing | Element size | Total payload bytes | Condition |
| --- | --- | --- | --- | --- |
| `AV16` | tag + `u32` size + records | **8 bytes** (padded from 7) | `8 * vertex_count * frame_count` | `model_flags & 0x10 != 0` and tag is `AV16` |
| `AV17` | sized chunk `AV17` | **8 bytes** | `8 * vertex_count * frame_count` | `model_flags & 0x10 != 0` and tag is `AV17` |
| `AFVX` | sized chunk `AFVX` | **4 bytes** | `4 * vertex_count * frame_count` | `model_flags & 0x10 == 0` (always for V007) |

**Vertex record layouts:**

- **`AFVX` (8-bit compressed, 4 bytes per vertex)**:
  | Offset | Field | Type | Endianness | Bytes | Meaning |
  | --- | --- | --- | --- | --- | --- |
  | 0 | `x` | `i8` | — | 1 | Compressed X coordinate. |
  | 1 | `y` | `i8` | — | 1 | Compressed Y coordinate. |
  | 2 | `z` | `i8` | — | 1 | Compressed Z coordinate. |
  | 3 | `normal_index` | `u8` | — | 1 | Index (`0..255`) into the 256-entry unit Gouraud normal table. |

- **`AV16` (legacy 16-bit compressed, 8 bytes per vertex)**:
  | Offset | Field | Type | Endianness | Bytes | Meaning |
  | --- | --- | --- | --- | --- | --- |
  | 0 | `x` | `i16` | little-endian | 2 | Compressed X coordinate. |
  | 2 | `y` | `i16` | little-endian | 2 | Compressed Y coordinate. |
  | 4 | `z` | `i16` | little-endian | 2 | Compressed Z coordinate. |
  | 6 | `normal_index` | `u8` | — | 1 | Index (`0..255`) into the 256-entry unit Gouraud normal table. |
  | 7 | `padding` | `u8` | — | 1 | Struct alignment padding byte (ignored). |

- **`AV17` (16-bit compressed with HQ normal, 8 bytes per vertex)**:
  | Offset | Field | Type | Endianness | Bytes | Meaning |
  | --- | --- | --- | --- | --- | --- |
  | 0 | `x` | `i16` | little-endian | 2 | Compressed X coordinate. |
  | 2 | `y` | `i16` | little-endian | 2 | Compressed Y coordinate. |
  | 4 | `z` | `i16` | little-endian | 2 | Compressed Z coordinate. |
  | 6 | `norm_h` | `u8` | — | 1 | Quantized heading angle. |
  | 7 | `norm_p` | `u8` | — | 1 | Quantized pitch angle. |

Vertices are stored frame-major: `index = frame_index * vertex_count + vertex_index`.

### 3.3 Frame Info, Reference Vertices, Mip Masks, and Mip Header

| # | Field | Framing / Type | Endianness | Bytes | Meaning |
| --- | --- | --- | --- | --- | --- |
| 1 | `frame_bboxes` | sized chunk `AFIN` (`bbox_f32[frame_count]`) | little-endian | `8 + 24 * frame_count` | Per-frame axis-aligned bounding box. |
| 2 | `main_mip_vertices` | sized chunk `AMMV` (`vec3_f32[vertex_count]`) | little-endian | `8 + 12 * vertex_count` | Uncompressed coordinates of a single reference pose (typically frame 0), not `frame_count * vertex_count`. |
| 3 | `vertex_mip_mask` | sized chunk `AVMK` (`u32[vertex_count]`) | little-endian | `8 + 4 * vertex_count` | Bitmask per vertex; bit `m` is set if the vertex is used in mip level `m`. |
| 4 | `mip_count` | sized chunk `IMIP` (`i32`) | little-endian | `8 + 4` | Number of LOD mip models (`0..32`). |
| 5 | `mip_switch_factors` | sized chunk `FMIP` (`f32[32]`) | little-endian | `8 + 128` | Fixed 32-element array of LOD switch distance factors. |

### 3.4 Mip Models (`mip_count` repetitions)

Each mip model record is parsed sequentially as defined in Section 5.

### 3.5 Texture Patches

Peek the next 4-byte chunk tag:

- **Format `PTC2`** (standard for V007–V010):
  1. Expect tag `PTC2` (4 bytes).
  2. Read **32** fixed patch entries sequentially:
     | Field | Type | Endianness | Bytes | Meaning |
     | --- | --- | --- | --- | --- |
     | `patch_name` | length-prefixed string | LE count | `4 + len` | Patch label. |
     | `texture_file` | dependency filename | `DFNM` + `i32` + bytes | `8 + len` | Patch texture path (may be empty). |
     | `mex_position` | `mex2` | little-endian | 8 | Patch offset `(u, v)` in mexels. |
     | `stretch` | `f32` | little-endian | 4 | Patch scale factor. |

- **Legacy format `STMK`** (accepted by reader):
  1. Sized chunk `STMK` containing `u32` bitmask `existing_mask` (`8 + 4` bytes).
  2. For bit `i` in `0..31`: if `(existing_mask & (1 << i)) != 0`, read a dependency filename (`DFNM` + length-prefixed string).
  3. After `STXW` and `STXH` (Section 3.6), read tag `POSS` (4 bytes), `u32` size (4 bytes), and **32** `mex2` offsets (`32 * 8 = 256` bytes).

### 3.6 Mapping Dimensions, Late Flags, Shadow Quality, Stretch, Center

| # | Field | Framing / Type | Endianness | Bytes | Version Condition | Meaning |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | `mex_width` | sized chunk `STXW` (`i32`) | little-endian | `8 + 4` | All | Reference mapping texture width in mexels. |
| 2 | `mex_height` | sized chunk `STXH` (`i32`) | little-endian | `8 + 4` | All | Reference mapping texture height in mexels. |
| 3 | Legacy patch offsets | tag `POSS` + `u32` + `mex2[32]` | little-endian | `8 + 256` | Only if patch tag was `STMK` | Patch `(u, v)` positions. |
| 4 | `model_flags` | `u32` | little-endian | 4 | **V007 only** | Model flags bitfield (Section 4.1). |
| 5 | `shadow_quality` | `i32` | little-endian | 4 | All | Maximum shadow quality level. |
| 6 | `stretch` | `vec3_f32` | little-endian | 12 | All | Static decompression/scale vector `(sx, sy, sz)`. |
| 7 | `center` | `vec3_f32` | little-endian | 12 | V007–V010 | Object origin/handle offset `(cx, cy, cz)`. |

### 3.7 Collision Boxes

For V007–V010 (multiple named collision boxes enabled):

| Field | Type | Endianness | Bytes | Meaning |
| --- | --- | --- | --- | --- |
| `collision_box_count` | `i32` | little-endian | 4 | Number of collision box entries. |

Repeated `collision_box_count` times:

| Field | Type | Endianness | Bytes | Meaning |
| --- | --- | --- | --- | --- |
| `box_min` | `vec3_f32` | little-endian | 12 | Minimum corner `(x, y, z)`. |
| `box_max` | `vec3_f32` | little-endian | 12 | Maximum corner `(x, y, z)`. |
| `box_name` | length-prefixed string | LE count | `4 + len` | Symbolic name of collision box. |

Optional collision shape flag (peek next 4 bytes):
- If equal to `COLI`: consume tag `COLI` (4 bytes) and read `collide_as_cube` (`i32`, 4 bytes, little-endian boolean: 0 = false, non-zero = true).
- Otherwise default `collide_as_cube = false` (do not consume bytes).

### 3.8 Attached Model Positions

For V007–V010:

| Field | Type | Endianness | Bytes | Meaning |
| --- | --- | --- | --- | --- |
| `attach_count` | `i32` | little-endian | 4 | Number of attachment anchor definitions. |

Repeated `attach_count` times:

| Field | Type | Endianness | Bytes | Meaning |
| --- | --- | --- | --- | --- |
| `center_vertex` | `i32` | little-endian | 4 | Model vertex index for attachment origin. |
| `front_vertex` | `i32` | little-endian | 4 | Model vertex index defining forward direction. |
| `up_vertex` | `i32` | little-endian | 4 | Model vertex index defining up direction. |
| `relative_placement` | `placement` | little-endian | 24 | Relative position (`vec3_f32`) and orientation (`angle3_f32`). |

### 3.9 Color Names

| Field | Type | Endianness | Bytes | Meaning |
| --- | --- | --- | --- | --- |
| `color_name_count` | sized chunk `ICLN` (`i32`) | little-endian | `8 + 4` | Number of non-empty color name entries (`0..32`). |

Repeated `color_name_count` times:

| Field | Type | Endianness | Bytes | Meaning |
| --- | --- | --- | --- | --- |
| `color_index` | `i32` | little-endian | 4 | Slot index (`0..31`). |
| `color_name` | length-prefixed string | LE count | `4 + len` | Name of this visibility/color bit. |

### 3.10 Animation Data (`ADAT`)

Immediately follows `ICLN` (note: **no** outer `ANIM` wrapper tag in `.mdl` files, unlike `.tex` files):

| Field | Type | Endianness | Bytes | Meaning |
| --- | --- | --- | --- | --- |
| Chunk tag | 4 ASCII bytes | raw | 4 | Must equal `ADAT`. |
| `anim_count` | `i32` | little-endian | 4 | Number of animation sequences. |

Repeated `anim_count` times:

| Field | Type | Endianness | Bytes | Meaning |
| --- | --- | --- | --- | --- |
| `name` | `u8[32]` | raw | 32 | Fixed-size null-terminated animation name buffer. |
| `secs_per_frame` | `f32` | little-endian | 4 | Seconds per frame. |
| `anim_frame_count` | `i32` | little-endian | 4 | Number of frame entries in sequence. |
| `frame_indices` | `i32[anim_frame_count]` | little-endian | `4 * anim_frame_count` | Indices into model frames (`0 .. frame_count - 1`). |

### 3.11 Trailing Global Material Colors (EOF)

| Field | Type | Endianness | Bytes | Version Condition | Meaning |
| --- | --- | --- | --- | --- | --- |
| `col_diffuse` | `color` (`u32`) | little-endian | 4 | **V010 only** | Global diffuse tint color (`0xRRGGBBAA`). |
| `col_reflections` | `color` (`u32`) | little-endian | 4 | **V009, V010 only** | Global reflection tint color (`0xRRGGBBAA`). |
| `col_specular` | `color` (`u32`) | little-endian | 4 | **V009, V010 only** | Global specular tint color (`0xRRGGBBAA`). |
| `col_bump` | `color` (`u32`) | little-endian | 4 | **V009, V010 only** | Global bump color/strength (`0xRRGGBBAA`). |

After the applicable trailing colors (or immediately after `ADAT` for V007–V008), the cursor is at EOF with zero trailing bytes.

Sources: `Sources/Engine/Models/Model.cpp:1100-1155`, `Sources/Engine/Models/Model.cpp:1330-1688`, `Sources/Engine/Base/Anim.cpp:560-578`.

---

## 4. Bitflags and Enumerations

### 4.1 Model Flags (`model_flags`)

| Bit | Mask | Meaning |
| --- | --- | --- |
| 0 | `0x00000001` | Billboard / face forward. |
| 1 | `0x00000002` | Reflections enabled. |
| 2 | `0x00000004` | Half-strength reflections. |
| 3 | `0x00000008` | Half face forward (Y-axis billboard). |
| 4 | `0x00000010` | 16-bit vertex compression (`AV16`/`AV17` instead of `AFVX`). |
| 5 | `0x00000020` | Stretch detail texture. |

### 4.2 Mip Model Flags (`mip_flags`)

| Bit | Mask | Meaning |
| --- | --- | --- |
| 0 | `0x00000001` | Patches visible in this mip. |
| 1 | `0x00000002` | Attached models visible in this mip. |

### 4.3 Surface Shading Type (`i32` enum)

| Value | Name |
| --- | --- |
| `-1` | Invalid |
| `0` | Fullbright (unlit) |
| `1` | Matte (smooth/Gouraud) |
| `2` | Flat (any value > 1 is remapped to 2 on load) |

### 4.4 Surface Translucency Type (`i32` enum)

| Value | Name |
| --- | --- |
| `-1` | Invalid |
| `0` | Opaque |
| `1` | Translucent (alpha blended) |
| `2` | Alpha Gouraud (obsolete) |
| `3` | Additive |
| `4` | Transparent (alpha cutout) |
| `5` | Multiplicative |

### 4.5 Surface Rendering Flags (`u32`)

| Bit | Mask | Meaning |
| --- | --- | --- |
| 0 | `0x00000001` | Double-sided polygons. |
| 1 | `0x00000002` | Always clip polygon (legacy). |
| 2 | `0x00000004` | Reflection layer enabled. |
| 3 | `0x00000008` | Invisible surface (skip rendering). |
| 4 | `0x00000010` | Specular layer enabled. |
| 5 | `0x00000020` | Diffuse texture layer enabled. |
| 6 | `0x00000040` | Bump map layer enabled. |
| 7 | `0x00000080` | New texture format marker (if clear on load, engine sets bits 5 and 7). |
| 8 | `0x00000100` | Cylindrical mapping (editor metadata). |
| 9 | `0x00000200` | Spherical mapping (editor metadata). |
| 10 | `0x00000400` | Internal fog marker. |
| 11 | `0x00000800` | Internal haze marker. |
| 12 | `0x00001000` | Detail texture layer enabled. |
| 13 | `0x00002000` | Selected (editor only). |
| 14 | `0x00004000` | Writes to depth buffer (opaque). |

Special visibility color masks:
- Bit 30 (`0x40000000`): always on mask.
- Bit 31 (`0x80000000`): always off mask.

Empirically, retail V010 animated models set `on_color_mask = 0x40000000` and `off_color_mask = 0x80000000` on surfaces, `mip_flags = 0x3` (patches and attached models visible), and emit `COLI` with `collide_as_cube = 0`.

Sources: `Sources/Engine/Models/Model_internal.h:37-71`, `Sources/Engine/Models/Model_internal.h:96-107`, `Sources/Engine/Models/Model_internal.h:158-159`, `Sources/Engine/Models/Model.cpp:694-706`.

---

## 5. Mip Model Record Layout

Each of the `mip_count` mip models is serialized sequentially as follows:

### 5.1 Polygons

| Field | Framing / Type | Endianness | Bytes | Meaning |
| --- | --- | --- | --- | --- |
| `polygon_count` | sized chunk `IPOL` (`i32`) | little-endian | `8 + 4` | Number of polygons in this mip. |

Repeated `polygon_count` times (peek tag: `MDPL` or `MDP2`):

- **`MDP2` (current)**:
  | Field | Type | Endianness | Bytes | Meaning |
  | --- | --- | --- | --- | --- |
  | Chunk tag | 4 ASCII bytes | raw | 4 | `MDP2`. |
  | `poly_vert_count` | `i32` | little-endian | 4 | Number of vertices in this polygon (3 = triangle, 4 = quad, etc.). |
  | `vertices` | `(i32, i32)[poly_vert_count]` | little-endian | `8 * poly_vert_count` | Pairs of `(model_vertex_index, tex_vertex_index)`. |
  | `render_flags` | `u32` | little-endian | 4 | Legacy per-polygon render flags. |
  | `color_alpha` | `u32` | little-endian | 4 | Polygon color and global alpha. |
  | `surface_index` | `i32` | little-endian | 4 | Index into this mip's surface list. |

- **`MDPL` (legacy)**:
  | Field | Type | Endianness | Bytes | Meaning |
  | --- | --- | --- | --- | --- |
  | Chunk tag | 4 ASCII bytes | raw | 4 | `MDPL`. |
  | `poly_vert_count` | sized chunk `IMPV` (`i32`) | little-endian | `8 + 4` | Number of vertices in this polygon. |
  | `vertices` | `(i32, i32)[poly_vert_count]` | little-endian | `8 * poly_vert_count` | Pairs of `(model_vertex_index, tex_vertex_index)`. |
  | `render_flags` | `u32` | little-endian | 4 | Legacy per-polygon render flags. |
  | `color_alpha` | `u32` | little-endian | 4 | Polygon color and global alpha. |
  | `surface_index` | `i32` | little-endian | 4 | Index into this mip's surface list. |
  | `legacy_on_color` | `u32` | little-endian | 4 | Ignored. |
  | `legacy_off_color` | `u32` | little-endian | 4 | Ignored. |

### 5.2 Texture Vertices

| Field | Type | Endianness | Bytes | Meaning |
| --- | --- | --- | --- | --- |
| `tex_vertex_count` | `i32` | little-endian | 4 | Number of texture vertices in this mip. |
| Chunk tag | 4 ASCII bytes | raw | 4 | `TXV2` (52-byte records) or other tag (28-byte records). |
| Chunk payload size | `u32` | little-endian | 4 | Total byte length of vertex array. |

Record layout for `TXV2` (**52 bytes** per vertex):

| Offset | Field | Type | Endianness | Bytes | Meaning |
| --- | --- | --- | --- | --- | --- |
| 0 | `uvw` | `vec3_f32` | little-endian | 12 | 3D mapping coordinate (editor data). |
| 12 | `uv_mex` | `mex2` | little-endian | 8 | Integer `(u, v)` texture coordinate in mexels. |
| 20 | `done_or_srf_vx` | `i32` | little-endian | 4 | Editor flag / runtime surface vertex index. |
| 24 | `model_vertex_index` | `i32` | little-endian | 4 | Index into model vertex array (`0 .. vertex_count - 1`). |
| 28 | `tangent_u` | `vec3_f32` | little-endian | 12 | Bump-mapping U tangent vector. |
| 40 | `tangent_v` | `vec3_f32` | little-endian | 12 | Bump-mapping V tangent vector. |

Record layout for non-`TXV2` in V007–V010 (observed as tag `TXVT` in retail archives; **28 bytes** per vertex): same fields at offsets 0..27, omitting `tangent_u` and `tangent_v` (defaulted to `(0, 0, 0)`).

### 5.3 Mapping Surfaces

| Field | Type | Endianness | Bytes | Meaning |
| --- | --- | --- | --- | --- |
| `surface_count` | `i32` | little-endian | 4 | Number of surfaces in this mip. |

Repeated `surface_count` times:

| Field | Type | Endianness | Bytes | Version Condition | Meaning |
| --- | --- | --- | --- | --- | --- |
| `name` | length-prefixed string | LE count | `4 + len` | V007–V010 | Surface name. |
| `offset_2d` | `vec3_f32` | little-endian | 12 | V007–V010 | Mapping editor 2D offset. |
| `hpb` | `vec3_f32` | little-endian | 12 | V007–V010 | Mapping orientation angles. |
| `zoom` | `f32` | little-endian | 4 | V007–V010 | Mapping zoom factor. |
| `shading_type` | `i32` | little-endian | 4 | V007–V010 | Shading enum (Section 4.3). |
| `translucency_type` | `i32` | little-endian | 4 | V007–V010 | Translucency enum (Section 4.4). |
| `rendering_flags` | `u32` | little-endian | 4 | V007–V010 | Surface flags (Section 4.5). |
| `poly_count` | `i32` | little-endian | 4 | V007–V010 | Number of polygon indices in this surface. |
| `poly_indices` | `i32[poly_count]` | little-endian | `4 * poly_count` | `poly_count > 0` | Indices into this mip's polygon list. |
| `tvx_count` | `i32` | little-endian | 4 | V007–V010 | Number of texture vertex indices in this surface. |
| `tvx_indices` | `i32[tvx_count]` | little-endian | `4 * tvx_count` | `tvx_count > 0` | Indices into this mip's texture vertex list. |
| `surface_color` | `color` (`u32`) | little-endian | 4 | V007–V010 | Editor/flat surface color. |
| `col_diffuse` | `color` (`u32`) | little-endian | 4 | **V010 only** | Per-surface diffuse tint color. |
| `col_reflections` | `color` (`u32`) | little-endian | 4 | **V010 only** | Per-surface reflection tint color. |
| `col_specular` | `color` (`u32`) | little-endian | 4 | **V010 only** | Per-surface specular tint color. |
| `col_bump` | `color` (`u32`) | little-endian | 4 | **V010 only** | Per-surface bump tint color. |
| `on_color_mask` | `u32` | little-endian | 4 | **V010 only** | Visibility bitmask (must be active). |
| `off_color_mask` | `u32` | little-endian | 4 | **V010 only** | Visibility bitmask (must be inactive). |

### 5.4 Mip Flags and Per-Patch Polygons

For V007–V010:

| Field | Type | Endianness | Bytes | Condition | Meaning |
| --- | --- | --- | --- | --- | --- |
| `mip_flags` | `u32` | little-endian | 4 | V007–V010 | Mip flags bitfield (Section 4.2). |
| `patch_count` | `i32` | little-endian | 4 | V007–V010 | Number of polygonal patch occupancy lists. |

Repeated `patch_count` times:

| Field | Type | Endianness | Bytes | Condition | Meaning |
| --- | --- | --- | --- | --- | --- |
| `occupied_count` | `i32` | little-endian | 4 | Always | Number of polygons covered by this patch. |
| `occupied_polys` | sized chunk `OCPL` (`i32[occupied_count]`) | little-endian | `8 + 4 * occupied_count` | `occupied_count > 0` | Polygon indices touched by this patch. |

Sources: `Sources/Engine/Models/Model.cpp:494-530`, `Sources/Engine/Models/Model.cpp:680-733`, `Sources/Engine/Models/Model.cpp:898-1009`.

---

## 6. Unpacking Formulas

### 6.1 Vertex Position Unpacking

Given model-level `stretch = (sx, sy, sz)` and `center = (cx, cy, cz)`:

```
compressed_center = (-cx / sx, -cy / sy, -cz / sz)
```

`stretch` and `center` are **model-global across all animation frames** (not per-frame), and `AV17` quantized coordinates span `[-32767, 32767]`.

For vertex `v` in frame `f`, with integer compressed coordinates `(qx, qy, qz)` (`i8` for `AFVX`, `i16` for `AV16`/`AV17`), and optional instance scale `(ox, oy, oz)` (default `(1, 1, 1)`):

```
total_stretch = (sx * ox, sy * oy, sz * oz)
position.x = (qx - compressed_center.x) * total_stretch.x
position.y = (qy - compressed_center.y) * total_stretch.y
position.z = (qz - compressed_center.z) * total_stretch.z
```

Note that `(qx - (-cx / sx)) * sx` simplifies to `qx * sx + cx` when no extra instance stretch is applied.

### 6.2 Normal Unpacking

- **8-bit (`AFVX`) and legacy 16-bit (`AV16`)**: look up the unit vector directly from the fixed 256-entry Gouraud normal table using `normal_index` (`0..255`).
- **16-bit HQ (`AV17`)**: convert quantized heading and pitch bytes `(h_byte, p_byte)` to angles in degrees and then to a unit vector:
  ```
  heading_deg = (h_byte / 255.0) * 360.0 - 180.0
  pitch_deg   = (p_byte / 255.0) * 180.0 - 90.0
  h = heading_deg * (pi / 180.0)
  p = pitch_deg   * (pi / 180.0)

  normal.x = -sin(h) * cos(p)
  normal.y =  sin(p)
  normal.z = -cos(h) * cos(p)
  ```

### 6.3 UV Coordinate Unpacking

Each texture vertex stores integer mexel coordinates `(u_mex, v_mex)`. Normalized UV coordinates are computed against the texture's mexel dimensions (typically the model's `mex_width` and `mex_height` for diffuse textures, or the bound layer texture's mexel dimensions for secondary layers):

```
u = u_mex / float(tex_mex_width)
v = v_mex / float(tex_mex_height)
```

### 6.4 Polygon Triangulation

Polygons with `n >= 3` vertices are converted to triangles via a simple fan anchored at vertex `0`:

```
for i in 2 .. n:
    emit_triangle(poly.verts[0], poly.verts[i - 1], poly.verts[i])
```

Sources: `Sources/Engine/Models/Model.cpp:80-124`, `Sources/Engine/Models/Model.cpp:1563-1566`, `Sources/Engine/Models/Model.cpp:2327-2351`, `Sources/Engine/Models/Normals.h:22-27`, `Sources/Engine/Models/RenderModel_View.cpp:529-569`, `Sources/Engine/Models/RenderModel_View.cpp:2084-2087`.
