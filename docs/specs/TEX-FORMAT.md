# `.tex` Binary Texture Format Specification (Versions 3 and 4)

This document specifies the binary layout of Serious Engine 1 texture files (`.tex`) for format versions **3** and **4**. All multi-byte integers and IEEE-754 floating-point values are **little-endian**.

---

## 1. Primitive Stream Encodings

All `.tex` records are built from the following primitive encodings:

| Primitive | Type | Endianness | Bytes | Condition | Meaning |
| --- | --- | --- | --- | --- | --- |
| Chunk tag | 4 ASCII bytes | raw byte order | 4 | Always | Four-character identifier (e.g., `TVER`, `TDAT`, `FRMS`, `ANIM`, `ADAT`, `BAST`, `FXDT`, `FXBF`, `FXB2`, `DTLT`, or four spaces `"    "`). Not null-terminated on disk. |
| Signed 32-bit integer | `i32` | little-endian | 4 | Always | Counts, versions, dimensions (`mexels` or pixels), byte sizes, frame indices. |
| Unsigned 32-bit integer | `u32` | little-endian | 4 | Always | Bitflags, effect class IDs, effect source type IDs. |
| IEEE-754 single float | `f32` | little-endian | 4 | Always | Animation frame duration in seconds. |
| Length-prefixed string | `i32` + `u8[len]` | little-endian count | `4 + len` | Always | Byte length `len` (>= 0) followed by `len` raw bytes without a trailing NUL terminator. |
| Dependency filename | 4-byte tag + length-prefixed string | raw tag, LE count | `8 + len` | Dictionary mode off | Starts with ASCII tag `DFNM`, followed by a length-prefixed string. Standalone `.tex` files never enable dictionary mode. |
| Fixed animation name | `u8[32]` | raw bytes | 32 | Inside `ADAT` | Null-terminated ASCII buffer of fixed 32-byte length. |

Sources: `Sources/Engine/Base/Types.h:27-35`, `Sources/Engine/Base/Types.h:83-85`, `Sources/Engine/Base/Types.h:113-120`, `Sources/Engine/Base/Stream.h:42-67`, `Sources/Engine/Base/Stream.cpp:489-516`, `Sources/Engine/Base/CTString.cpp:308-329`, `Sources/Engine/Base/FileName.cpp:196-218`, `Sources/Engine/Base/Anim.h:26-27`.

---

## 2. File Structure and Top-Level Chunk Loop

A `.tex` file begins with a mandatory version header, followed by a sequence of self-identifying chunks read until end-of-file (EOF) or a 4-space sentinel tag (`"    "`, bytes `0x20 0x20 0x20 0x20`).

### 2.1 File Header (`TVER`)

| Field | Type | Endianness | Bytes | Condition | Meaning |
| --- | --- | --- | --- | --- | --- |
| Header tag | 4 ASCII bytes | raw | 4 | Always | Must equal `TVER`. |
| Format version | `i32` | little-endian | 4 | Always | Must equal `3` or `4`. Any other value is invalid. |

### 2.2 Chunk Dispatch

After `TVER`, read a 4-byte chunk tag repeatedly until EOF:

| Chunk tag | Version support | Purpose |
| --- | --- | --- |
| `"    "` | v3, v4 | Early stop sentinel; stop reading immediately. |
| `TDAT` | v3, v4 | Texture metadata (flags, mexel dimensions, mipmap counts, frame count). |
| `FRMS` | v3, v4 | Raw pixel data for all frames. |
| `ANIM` | v3, v4 | Embedded animation table (wraps an `ADAT` sub-chunk). |
| `BAST` | v3, v4 | Base texture dependency filename (used by procedural effect textures). |
| `FXDT` | v3, v4 | Procedural effect definition and source list. |
| `FXBF` | v3, v4 | Legacy saved effect simulation buffers (skipped on load). |
| `FXB2` | v4 (accepted in loop) | Current saved effect simulation buffers. |
| `DTLT` | v3, v4 | Legacy detail texture filename (read and discarded). |
| Any other | — | Parse error (unrecognized chunk tag). |

Sources: `Sources/Engine/Graphics/Texture.cpp:702-887`.

---

## 3. Texture Metadata Chunk (`TDAT`)

Immediately follows the 4-byte tag `TDAT`:

| Field | Type | Endianness | Bytes | Condition | Meaning |
| --- | --- | --- | --- | --- | --- |
| `flags` | `u32` | little-endian | 4 | v3 and v4 | On-disk texture flags (see Section 3.1). |
| `mex_width` | `i32` | little-endian | 4 | v3 and v4 | Logical texture width in mexels (mip level 0 units). |
| `mex_height` | `i32` | little-endian | 4 | v3 and v4 | Logical texture height in mexels (mip level 0 units). |
| `fine_mip_levels` | `i32` | little-endian | 4 | v3 and v4 | Number of bilinearly filtered mip levels. |
| `mip_level_count` | `i32` | little-endian | 4 | **v3 only** | Total stored mip level count (discarded in favor of computed count in v4). |
| `first_mip_level` | `i32` | little-endian | 4 | v3 and v4 | Highest-quality stored mip level index (0 = full mexel resolution). |
| `frame_size_bytes` | `i32` | little-endian | 4 | **v3 only** | Stored byte size of one frame (including its mip chain on disk in v3). |
| `frame_count` | `i32` | little-endian | 4 | v3 and v4 | Number of animation frames stored in `FRMS`. |

### 3.1 On-Disk Flags (`flags`)

Only bits 0 and 1 are persisted to disk when writing v4 files. Other bits in the engine's runtime flag word are memory-only.

| Bit | Mask | Name | Meaning |
| --- | --- | --- | --- |
| 0 | `0x00000001` | Alpha channel | Texture carries an explicit alpha channel (v4: 32-bit RGBA; v3: 16-bit RGBA4444). When clear, texture is opaque (v4: 24-bit RGB; v3: 16-bit RGB555x1). |
| 1 | `0x00000002` | Prefer 32-bit | Hint requesting 32-bit upload quality when supported. |
| 30 | `0x40000000` | Was old format | Runtime-only flag set when loaded from format version 3. |

### 3.2 Effective Pixel Dimensions

The base pixel dimensions of the stored finest mipmap are derived from the mexel dimensions and `first_mip_level`:

```
pix_width  = mex_width  >> first_mip_level
pix_height = mex_height >> first_mip_level
```

Both `pix_width` and `pix_height` are powers of two in valid assets.

Sources: `Sources/Engine/Graphics/Texture.h:29-48`, `Sources/Engine/Graphics/Texture.h:89-97`, `Sources/Engine/Graphics/Texture.cpp:718-739`, `Sources/Engine/Graphics/Texture.cpp:1027-1039`.

---

## 4. Mipmap Count and Offset Formulas

For a texture whose finest mipmap has pixel dimensions `(w, h)`:

1. **Total mipmap count** (down to 1×1 or 1×N / N×1):
   ```
   mip_count(w, h) = floor(log2(min(w, h))) + 1
   ```
2. **Mipmap offset (in pixels)** for level `level` (0 = finest, or total pixel count of the full chain when `level >= mip_count(w, h)`, e.g. `level = 15`):
   ```
   function mipmap_offset_pixels(level, w, h):
       count = min(mip_count(w, h), level)
       total = 0
       mip_pixels = w * h
       for i in 0 .. count:
           total += mip_pixels
           mip_pixels >>= 2
       return total
   ```
3. **Full in-memory 32-bit RGBA frame size (bytes)**:
   ```
   frame_bytes_rgba = mipmap_offset_pixels(15, pix_width, pix_height) * 4
   ```

Sources: `Sources/Engine/Graphics/GfxLibrary.h:336-340`, `Sources/Engine/Graphics/Graphics.cpp:52-64`, `Sources/Engine/Graphics/Texture.cpp:736-738`.

---

## 5. Pixel Frame Data Chunk (`FRMS`)

The `FRMS` chunk contains raw pixel payloads with no per-chunk byte-length header. Its exact byte length is determined by `TDAT`.

### 5.1 Version 4 Layout

Version 4 stores **only the finest mipmap** for each frame (smaller mipmaps are regenerated at load time).

| Condition | Bytes per pixel | Bytes per frame | Total `FRMS` bytes |
| --- | --- | --- | --- |
| Alpha flag (`0x01`) **set** | 4 | `pix_width * pix_height * 4` | `pix_width * pix_height * 4 * frame_count` |
| Alpha flag (`0x01`) **clear** | 3 | `pix_width * pix_height * 3` | `pix_width * pix_height * 3 * frame_count` |

Pixel byte order on disk in v4:
- **With alpha (`TEX_ALPHACHANNEL` set)**: consecutive bytes `[R, G, B, A]` per pixel, row-major from top-left.
- **Without alpha (`TEX_ALPHACHANNEL` clear)**: consecutive bytes `[R, G, B]` per pixel, row-major from top-left. Expand to RGBA by appending `A = 255` (`0xFF`).

(In memory, the engine stores each texel as a byte-swapped `0xRRGGBBAA` integer, which on little-endian x86 places the four bytes in memory order `[R, G, B, A]`.)

### 5.2 Version 3 Layout

Version 3 stores `frame_size_bytes * frame_count` raw bytes in `FRMS`, containing 16-bit packed texels (2 bytes per texel) with space for the full mipmap chain.

- Total bytes read from `FRMS`: `frame_size_bytes * frame_count`.
- Stride between frames in 16-bit words during conversion:
  ```
  frame_pixels_with_mips = mipmap_offset_pixels(15, pix_width, pix_height)
  frame_start_word = frame_index * frame_pixels_with_mips
  ```
- Only the finest mipmap (`pix_width * pix_height` words starting at `frame_start_word`) is decoded to RGBA8; any remaining bytes in the frame's mip chain are skipped/regenerated.

### 5.3 Version 3 Pixel Decoding (Pseudocode)

For each 16-bit little-endian unsigned word `w` in the finest mipmap of a frame:

```
if (flags & 0x01) != 0:
    // Packed RGBA4444 (R:15..12, G:11..8, B:7..4, A:3..0)
    r = (w & 0xF000) >> 8
    g = (w & 0x0F00) >> 4
    b = (w & 0x00F0)
    a = (w & 0x000F) << 4
    // Replicate high nibble into low nibble
    r = r | (r >> 4)
    g = g | (g >> 4)
    b = b | (b >> 4)
    a = a | (a >> 4)
else:
    // Packed RGB555x1 (R:15..11, G:10..6, B:5..1, bit 0 unused, opaque alpha)
    r = (w & 0xF800) >> 8
    g = (w & 0x07C0) >> 3
    b = (w & 0x003E) << 2
    a = 0xFF
    // Replicate top 3 bits into bottom 3 bits
    r = r | (r >> 5)
    g = g | (g >> 5)
    b = b | (b >> 5)

output_rgba = [r, g, b, a]
```

Sources: `Sources/Engine/Graphics/Color.h:108-115`, `Sources/Engine/Graphics/Color.h:147-150`, `Sources/Engine/Graphics/Color.h:202-230`, `Sources/Engine/Graphics/Graphics.cpp:84-109`, `Sources/Engine/Graphics/Texture.cpp:504-563`, `Sources/Engine/Graphics/Texture.cpp:741-781`, `Sources/Engine/Graphics/Texture.cpp:1040-1064`.

---

## 6. Animation Chunk (`ANIM`)

When encountered, `ANIM` is immediately followed by an embedded `ADAT` block:

| Field | Type | Endianness | Bytes | Condition | Meaning |
| --- | --- | --- | --- | --- | --- |
| Sub-chunk tag | 4 ASCII bytes | raw | 4 | Always | Must equal `ADAT`. |
| `anim_count` | `i32` | little-endian | 4 | Always | Number of animation entries following. |

Repeated `anim_count` times:

| Field | Type | Endianness | Bytes | Condition | Meaning |
| --- | --- | --- | --- | --- | --- |
| `name` | `u8[32]` | raw | 32 | Always | Fixed-size null-terminated animation name buffer. |
| `secs_per_frame` | `f32` | little-endian | 4 | Always | Duration of one frame in seconds. |
| `anim_frame_count` | `i32` | little-endian | 4 | Always | Number of frame indices in this animation. |
| `frame_indices` | `i32[anim_frame_count]` | little-endian | `4 * anim_frame_count` | Always | Indices into the texture's frame list (`0 .. frame_count - 1`). |

Sources: `Sources/Engine/Graphics/Texture.cpp:782-787`, `Sources/Engine/Base/Anim.h:26-27`, `Sources/Engine/Base/Anim.cpp:447-464`, `Sources/Engine/Base/Anim.cpp:560-578`.

---

## 7. Procedural Effect and Auxiliary Chunks

### 7.1 Base Texture Chunk (`BAST`)

| Field | Type | Endianness | Bytes | Condition | Meaning |
| --- | --- | --- | --- | --- | --- |
| `base_texture` | dependency filename | `DFNM` + `i32` + bytes | `8 + len` | Always | Relative path of base texture. Empty string means no base texture. Must not match the file's own path. |

### 7.2 Effect Definition Chunk (`FXDT`)

| Field | Type | Endianness | Bytes | Condition | Meaning |
| --- | --- | --- | --- | --- | --- |
| `effect_class` | `u32` | little-endian | 4 | v3 and v4 | Index into global effect preset table (see Section 7.2.1). |
| `buffer_width` | `i32` | little-endian | 4 | **v4 only** | Width of effect simulation buffer. |
| `buffer_height` | `i32` | little-endian | 4 | **v4 only** | Height of effect simulation buffer. |
| `legacy_props` | `u8[64]` | raw | 64 | **v3 only** | Unused global properties block (skipped). |
| `source_count` | `i32` | little-endian | 4 | v3 and v4 | Number of effect source records following. |

Repeated `source_count` times:

| Field | Type | Endianness | Bytes | Condition | Meaning |
| --- | --- | --- | --- | --- | --- |
| `source_type` | `u32` | little-endian | 4 | v3 and v4 | Effect source type index (depends on water vs. fire/plasma class). |
| `source_props` | `u8[64]` | raw | 64 | v3 and v4 | Opaque 64-byte source parameters block. |
| `pixel_count` | `i32` | little-endian | 4 | v3 and v4 | Number of pixel records following. |
| `pixels` | `u8[8 * pixel_count]` | raw | `8 * pixel_count` | `pixel_count > 0` | Array of 8-byte opaque effect pixel records. |

#### 7.2.1 Effect Class Preset Table

| Value | Preset Name | Family | Buffer Element Format |
| --- | --- | --- | --- |
| 0 | Water Fast | Water | `i16` (2 bytes), height padded by +2 rows |
| 1 | Water Medium | Water | `i16` (2 bytes), height padded by +2 rows |
| 2 | Water Slow | Water | `i16` (2 bytes), height padded by +2 rows |
| 3 | (unnamed) | Water | `i16` (2 bytes), height padded by +2 rows |
| 4 | Plasma Tile | Fire/Plasma | `u8` (1 byte) |
| 5 | Plasma Up | Fire/Plasma | `u8` (1 byte) |
| 6 | Plasma Up Tile | Fire/Plasma | `u8` (1 byte) |
| 7 | Plasma Down | Fire/Plasma | `u8` (1 byte) |
| 8 | Plasma Down Tile | Fire/Plasma | `u8` (1 byte) |
| 9 | Plasma Up Slow | Fire/Plasma | `u8` (1 byte) |
| 10 | Fire | Fire/Plasma | `u8` (1 byte) |

One effect buffer's byte size (`buf_bytes`) is:
- For **Water** classes (0..3): `buffer_width * (buffer_height + 2) * 2`
- For **Fire/Plasma** classes (4..10): `buffer_width * buffer_height`

### 7.3 Legacy Effect Buffer Chunk (`FXBF`)

Skipped when encountered:

| Condition | Bytes to skip |
| --- | --- |
| **v3** | `2 * pix_width * pix_height * 2` |
| **v4**, Fire/Plasma | `2 * buf_bytes` |
| **v4**, Water | `4 * buf_bytes` (note: v4 reader computes `buf_bytes` including `* 2` for `i16`, then doubles it again before multiplying by 2 for the two buffers) |

### 7.4 Effect Buffer Chunk (`FXB2`)

| Field | Type | Endianness | Bytes | Condition | Meaning |
| --- | --- | --- | --- | --- | --- |
| `buffer_1` | `u8[buf_bytes]` | raw | `buf_bytes` | Always | First simulation state buffer. |
| `buffer_2` | `u8[buf_bytes]` | raw | `buf_bytes` | Always | Second simulation state buffer. |

### 7.5 Legacy Detail Texture Chunk (`DTLT`)

| Field | Type | Endianness | Bytes | Condition | Meaning |
| --- | --- | --- | --- | --- | --- |
| `detail_texture` | dependency filename | `DFNM` + `i32` + bytes | `8 + len` | Always | Read and discarded for compatibility. |

Sources: `Sources/Engine/Graphics/Texture.cpp:335-366`, `Sources/Engine/Graphics/Texture.cpp:788-881`, `Sources/Engine/Graphics/Texture.cpp:1066-1102`, `Sources/Engine/Graphics/TextureEffects.h:26-32`, `Sources/Engine/Graphics/TextureEffects.cpp:2519-2607`.

---

## 8. Complete Parse Order Summary (EOF Verification)

A conformant reader parses a `.tex` file from offset `0` to EOF as follows:

1. Read `TVER` (4 bytes) and `version` (`i32`, must be `3` or `4`).
2. Loop while not at EOF:
   - Read 4-byte chunk tag.
   - If `"    "`, stop.
   - Dispatch to `TDAT`, `FRMS`, `ANIM`, `BAST`, `FXDT`, `FXBF`, `FXB2`, or `DTLT` per Sections 3–7.
   - Any unrecognized tag is an error.
3. For standard (non-effect) textures, expect `TDAT`, `FRMS`, and `ANIM` (in typical writer order: `TVER` → `TDAT` → `FRMS` → `ANIM` [→ `BAST`]).
4. For effect textures, typical writer order is `TVER` → `TDAT` → `FXDT` [→ `FXB2`] → `ANIM` [→ `BAST`].
5. When reading finishes cleanly, the cursor sits exactly at EOF (or immediately after a `"    "` sentinel) with zero trailing unconsumed bytes.

Sources: `Sources/Engine/Graphics/Texture.cpp:702-887`, `Sources/Engine/Graphics/Texture.cpp:1022-1114`.
