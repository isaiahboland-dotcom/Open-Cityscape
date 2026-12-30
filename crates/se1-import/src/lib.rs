pub mod gro;
mod json_mini;
pub mod mdl;
mod mdl_anim;
mod mdl_encode;
pub mod tex;
pub mod wld;
mod wld_brush;
mod wld_encode;
mod wld_json;

use std::fmt;

/// Parse or validation error with byte offset and optional context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub offset: usize,
    pub message: String,
    pub context: Option<String>,
}

impl Error {
    pub fn new(offset: usize, message: impl Into<String>) -> Self {
        Self {
            offset,
            message: message.into(),
            context: None,
        }
    }

    pub fn with_context(mut self, context: impl Into<String>) -> Self {
        self.context = Some(context.into());
        self
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(ctx) = &self.context {
            write!(
                f,
                "[{ctx}] offset 0x{:X} ({}): {}",
                self.offset, self.offset, self.message
            )
        } else {
            write!(
                f,
                "offset 0x{:X} ({}): {}",
                self.offset, self.offset, self.message
            )
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

/// Format a 4-byte chunk tag for diagnostics.
pub fn format_tag(tag: [u8; 4]) -> String {
    let mut out = String::with_capacity(4);
    for b in tag {
        if b.is_ascii_graphic() || b == b' ' {
            out.push(b as char);
        } else {
            out.push('.');
        }
    }
    format!(
        "'{}' (0x{:02X}{:02X}{:02X}{:02X})",
        out, tag[0], tag[1], tag[2], tag[3]
    )
}

/// Bounds-checked little-endian binary reader.
#[derive(Debug, Clone)]
pub struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    pub fn pos(&self) -> usize {
        self.pos
    }

    pub fn set_pos(&mut self, pos: usize) -> Result<()> {
        if pos > self.data.len() {
            return Err(self.err_at(
                pos,
                format!("seek out of bounds: {pos} > {}", self.data.len()),
            ));
        }
        self.pos = pos;
        Ok(())
    }

    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    pub fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    pub fn is_eof(&self) -> bool {
        self.pos >= self.data.len()
    }

    pub fn peek_bytes(&self, len: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(len)?;
        self.data.get(self.pos..end)
    }

    pub fn peek_tag(&self) -> Option<[u8; 4]> {
        let slice = self.peek_bytes(4)?;
        Some([slice[0], slice[1], slice[2], slice[3]])
    }

    pub fn err(&self, message: impl Into<String>) -> Error {
        Error::new(self.pos, message)
    }

    pub fn err_at(&self, offset: usize, message: impl Into<String>) -> Error {
        Error::new(offset, message)
    }

    pub fn read_bytes(&mut self, len: usize) -> Result<&'a [u8]> {
        let end = self
            .pos
            .checked_add(len)
            .ok_or_else(|| self.err(format!("byte length overflow: {len}")))?;
        if end > self.data.len() {
            return Err(self.err(format!(
                "unexpected EOF: need {len} bytes, only {} remaining",
                self.remaining()
            )));
        }
        let slice = &self.data[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    pub fn skip(&mut self, len: usize) -> Result<()> {
        let _ = self.read_bytes(len)?;
        Ok(())
    }

    pub fn read_array<const N: usize>(&mut self) -> Result<[u8; N]> {
        let slice = self.read_bytes(N)?;
        let mut arr = [0u8; N];
        arr.copy_from_slice(slice);
        Ok(arr)
    }

    pub fn read_tag(&mut self) -> Result<[u8; 4]> {
        self.read_array::<4>()
    }

    pub fn expect_tag(&mut self, expected: [u8; 4]) -> Result<()> {
        let start = self.pos;
        let got = self.read_tag()?;
        if got != expected {
            return Err(self.err_at(
                start,
                format!(
                    "expected chunk tag {}, got {}",
                    format_tag(expected),
                    format_tag(got)
                ),
            ));
        }
        Ok(())
    }

    pub fn read_u8(&mut self) -> Result<u8> {
        Ok(self.read_array::<1>()?[0])
    }

    pub fn read_i8(&mut self) -> Result<i8> {
        Ok(self.read_u8()? as i8)
    }

    pub fn read_u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.read_array::<2>()?))
    }

    pub fn read_i16(&mut self) -> Result<i16> {
        Ok(i16::from_le_bytes(self.read_array::<2>()?))
    }

    pub fn read_u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.read_array::<4>()?))
    }

    pub fn read_i32(&mut self) -> Result<i32> {
        Ok(i32::from_le_bytes(self.read_array::<4>()?))
    }

    pub fn read_u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.read_array::<8>()?))
    }

    pub fn read_i64(&mut self) -> Result<i64> {
        Ok(i64::from_le_bytes(self.read_array::<8>()?))
    }

    pub fn read_f32(&mut self) -> Result<f32> {
        Ok(f32::from_le_bytes(self.read_array::<4>()?))
    }

    pub fn read_f64(&mut self) -> Result<f64> {
        Ok(f64::from_le_bytes(self.read_array::<8>()?))
    }

    pub fn read_vec3_f32(&mut self) -> Result<[f32; 3]> {
        Ok([self.read_f32()?, self.read_f32()?, self.read_f32()?])
    }

    pub fn read_vec3_f64(&mut self) -> Result<[f64; 3]> {
        Ok([self.read_f64()?, self.read_f64()?, self.read_f64()?])
    }

    pub fn read_quat_f32(&mut self) -> Result<[f32; 4]> {
        Ok([
            self.read_f32()?,
            self.read_f32()?,
            self.read_f32()?,
            self.read_f32()?,
        ])
    }

    pub fn read_mat3_f32(&mut self) -> Result<[f32; 9]> {
        let mut m = [0.0f32; 9];
        for v in &mut m {
            *v = self.read_f32()?;
        }
        Ok(m)
    }

    pub fn read_plane_f32(&mut self) -> Result<Plane3f> {
        Ok(Plane3f {
            normal: self.read_vec3_f32()?,
            distance: self.read_f32()?,
        })
    }

    pub fn read_plane_f64(&mut self) -> Result<Plane3d> {
        Ok(Plane3d {
            normal: self.read_vec3_f64()?,
            distance: self.read_f64()?,
        })
    }

    pub fn read_aabbox_f32(&mut self) -> Result<AaBBox3f> {
        Ok(AaBBox3f {
            min: self.read_vec3_f32()?,
            max: self.read_vec3_f32()?,
        })
    }

    pub fn read_placement(&mut self) -> Result<Placement3D> {
        Ok(Placement3D {
            position: self.read_vec3_f32()?,
            angles: self.read_vec3_f32()?,
        })
    }

    pub fn read_mex2(&mut self) -> Result<[i32; 2]> {
        Ok([self.read_i32()?, self.read_i32()?])
    }

    /// Reads a length-prefixed string: `i32` byte length (>= 0) followed by raw bytes without NUL.
    pub fn read_string(&mut self) -> Result<String> {
        let len_offset = self.pos;
        let len = self.read_i32()?;
        if len < 0 {
            return Err(self.err_at(len_offset, format!("negative string length: {len}")));
        }
        let bytes = self.read_bytes(len as usize)?;
        Ok(String::from_utf8_lossy(bytes).into_owned())
    }

    /// Reads a dependency filename (`DFNM` tag + length-prefixed string).
    pub fn read_dfnm(&mut self) -> Result<String> {
        self.expect_tag(*b"DFNM")?;
        self.read_string()
    }

    /// Reads a sized chunk header (`tag` + `i32` payload size >= 0) and returns the payload size.
    pub fn read_sized_chunk_header(&mut self, expected: [u8; 4]) -> Result<usize> {
        self.expect_tag(expected)?;
        let size_offset = self.pos;
        let size = self.read_i32()?;
        if size < 0 {
            return Err(self.err_at(
                size_offset,
                format!(
                    "negative payload size {size} for chunk {}",
                    format_tag(expected)
                ),
            ));
        }
        Ok(size as usize)
    }

    /// Reads a sized chunk (`tag` + `i32` size + payload slice).
    pub fn read_sized_chunk_payload(&mut self, expected: [u8; 4]) -> Result<&'a [u8]> {
        let size = self.read_sized_chunk_header(expected)?;
        self.read_bytes(size)
    }

    /// Reads a sized chunk whose payload must be a single `i32` (4 bytes).
    pub fn read_sized_chunk_i32(&mut self, expected: [u8; 4]) -> Result<i32> {
        let header_pos = self.pos;
        let size = self.read_sized_chunk_header(expected)?;
        if size != 4 {
            return Err(self.err_at(
                header_pos,
                format!(
                    "chunk {} expected payload size 4, got {size}",
                    format_tag(expected)
                ),
            ));
        }
        self.read_i32()
    }

    /// Reads a sized chunk whose payload must be a single `u32` (4 bytes).
    pub fn read_sized_chunk_u32(&mut self, expected: [u8; 4]) -> Result<u32> {
        let header_pos = self.pos;
        let size = self.read_sized_chunk_header(expected)?;
        if size != 4 {
            return Err(self.err_at(
                header_pos,
                format!(
                    "chunk {} expected payload size 4, got {size}",
                    format_tag(expected)
                ),
            ));
        }
        self.read_u32()
    }

    /// Reads a fixed 32-byte null-terminated ASCII animation name buffer.
    pub fn read_fixed_name_32(&mut self) -> Result<String> {
        let buf = self.read_array::<32>()?;
        let end = buf.iter().position(|&b| b == 0).unwrap_or(32);
        Ok(String::from_utf8_lossy(&buf[..end]).into_owned())
    }
}

/// 3D placement: position `(x, y, z)` and orientation `(heading, pitch, bank)` in degrees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement3D {
    pub position: [f32; 3],
    pub angles: [f32; 3],
}

/// Single-precision plane: unit normal `(nx, ny, nz)` and signed distance `d`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plane3f {
    pub normal: [f32; 3],
    pub distance: f32,
}

/// Double-precision plane: unit normal `(nx, ny, nz)` and signed distance `d`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plane3d {
    pub normal: [f64; 3],
    pub distance: f64,
}

/// Axis-aligned 3D bounding box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AaBBox3f {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

/// Shared animation sequence entry stored inside `ADAT`.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimSequence {
    pub name: String,
    pub secs_per_frame: f32,
    pub frame_indices: Vec<i32>,
}

/// Shared animation table chunk (`ADAT`) used by both `.tex` and `.mdl`.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimData {
    pub animations: Vec<AnimSequence>,
}

/// Reads an `ADAT` chunk (`ADAT` tag + `i32` count + animation entries).
pub fn read_anim_data(r: &mut Reader<'_>) -> Result<AnimData> {
    r.expect_tag(*b"ADAT")?;
    let count_pos = r.pos();
    let count = r.read_i32()?;
    if count < 0 {
        return Err(r.err_at(count_pos, format!("negative ADAT animation count: {count}")));
    }
    let mut animations = Vec::with_capacity(count as usize);
    for i in 0..count {
        let name = r.read_fixed_name_32()?;
        let secs_per_frame = r.read_f32()?;
        let fc_pos = r.pos();
        let frame_count = r.read_i32()?;
        if frame_count < 0 {
            return Err(r.err_at(
                fc_pos,
                format!("negative frame count {frame_count} in ADAT animation {i} ({name})"),
            ));
        }
        let mut frame_indices = Vec::with_capacity(frame_count as usize);
        for _ in 0..frame_count {
            frame_indices.push(r.read_i32()?);
        }
        animations.push(AnimSequence {
            name,
            secs_per_frame,
            frame_indices,
        });
    }
    Ok(AnimData { animations })
}

/// Little-endian binary writer for Serious Engine 1 assets.
#[derive(Debug, Default, Clone)]
pub struct Writer {
    buf: Vec<u8>,
}

impl Writer {
    pub fn new() -> Self {
        Self { buf: Vec::new() }
    }

    pub fn with_capacity(cap: usize) -> Self {
        Self {
            buf: Vec::with_capacity(cap),
        }
    }

    pub fn into_inner(self) -> Vec<u8> {
        self.buf
    }

    pub fn len(&self) -> usize {
        self.buf.len()
    }

    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    pub fn write_bytes(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    pub fn write_tag(&mut self, tag: [u8; 4]) {
        self.buf.extend_from_slice(&tag);
    }

    pub fn write_u8(&mut self, v: u8) {
        self.buf.push(v);
    }

    pub fn write_i8(&mut self, v: i8) {
        self.buf.push(v as u8);
    }

    pub fn write_u16(&mut self, v: u16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn write_i16(&mut self, v: i16) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn write_u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn write_i32(&mut self, v: i32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn write_f32(&mut self, v: f32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn write_f64(&mut self, v: f64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    pub fn write_vec3_f32(&mut self, v: [f32; 3]) {
        self.write_f32(v[0]);
        self.write_f32(v[1]);
        self.write_f32(v[2]);
    }

    pub fn write_vec3_f64(&mut self, v: [f64; 3]) {
        self.write_f64(v[0]);
        self.write_f64(v[1]);
        self.write_f64(v[2]);
    }

    pub fn write_placement(&mut self, p: Placement3D) {
        self.write_vec3_f32(p.position);
        self.write_vec3_f32(p.angles);
    }

    pub fn write_mat3_f32(&mut self, m: [f32; 9]) {
        for v in m {
            self.write_f32(v);
        }
    }

    pub fn write_plane_f32(&mut self, p: Plane3f) {
        self.write_vec3_f32(p.normal);
        self.write_f32(p.distance);
    }

    pub fn write_plane_f64(&mut self, p: Plane3d) {
        self.write_vec3_f64(p.normal);
        self.write_f64(p.distance);
    }

    pub fn write_aabbox_f32(&mut self, b: AaBBox3f) {
        self.write_vec3_f32(b.min);
        self.write_vec3_f32(b.max);
    }

    pub fn write_quat_f32(&mut self, q: [f32; 4]) {
        for v in q {
            self.write_f32(v);
        }
    }

    /// Overwrites a little-endian `i32` at an existing byte offset in the buffer.
    pub fn patch_i32(&mut self, offset: usize, val: i32) {
        self.buf[offset..offset + 4].copy_from_slice(&val.to_le_bytes());
    }

    pub fn write_mex2(&mut self, v: [i32; 2]) {
        self.write_i32(v[0]);
        self.write_i32(v[1]);
    }

    /// Writes a length-prefixed string: `i32` byte length followed by raw bytes without NUL.
    pub fn write_string(&mut self, s: &str) {
        let bytes = s.as_bytes();
        self.write_i32(bytes.len() as i32);
        self.write_bytes(bytes);
    }

    /// Writes a dependency filename (`DFNM` tag + length-prefixed string).
    pub fn write_dfnm(&mut self, s: &str) {
        self.write_tag(*b"DFNM");
        self.write_string(s);
    }

    /// Writes a fixed 32-byte null-terminated ASCII animation name buffer.
    /// Names longer than 31 bytes are truncated at a UTF-8 char boundary.
    pub fn write_fixed_name_32(&mut self, s: &str) {
        let mut out = [0u8; 32];
        let mut len = s.len().min(31);
        while len > 0 && !s.is_char_boundary(len) {
            len -= 1;
        }
        out[..len].copy_from_slice(&s.as_bytes()[..len]);
        self.write_bytes(&out);
    }

    /// Writes a sized chunk (`tag` + `i32` payload size + payload).
    pub fn write_sized_chunk(&mut self, tag: [u8; 4], payload: &[u8]) {
        self.write_tag(tag);
        self.write_i32(payload.len() as i32);
        self.write_bytes(payload);
    }

    /// Writes a sized chunk whose payload is a single `i32` (4 bytes).
    pub fn write_sized_chunk_i32(&mut self, tag: [u8; 4], val: i32) {
        self.write_tag(tag);
        self.write_i32(4);
        self.write_i32(val);
    }

    /// Writes a sized chunk whose payload is a single `u32` (4 bytes).
    pub fn write_sized_chunk_u32(&mut self, tag: [u8; 4], val: u32) {
        self.write_tag(tag);
        self.write_i32(4);
        self.write_u32(val);
    }
}

/// Writes an `ADAT` chunk (`ADAT` tag + `i32` count + animation entries).
pub fn write_anim_data(w: &mut Writer, anim: &AnimData) {
    w.write_tag(*b"ADAT");
    w.write_i32(anim.animations.len() as i32);
    for seq in &anim.animations {
        w.write_fixed_name_32(&seq.name);
        w.write_f32(seq.secs_per_frame);
        w.write_i32(seq.frame_indices.len() as i32);
        for &idx in &seq.frame_indices {
            w.write_i32(idx);
        }
    }
}
