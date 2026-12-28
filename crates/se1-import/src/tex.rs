use crate::{
    format_tag, read_anim_data, write_anim_data, AnimData, AnimSequence, Error, Reader, Result,
    Writer,
};

/// On-disk flag: texture carries an explicit alpha channel.
pub const TEX_FLAG_ALPHA: u32 = 0x0000_0001;
/// On-disk flag: hint requesting 32-bit upload quality.
pub const TEX_FLAG_PREFER_32BIT: u32 = 0x0000_0002;

/// Parsed `TDAT` metadata chunk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TexMetadata {
    pub flags: u32,
    pub mex_width: i32,
    pub mex_height: i32,
    pub fine_mip_levels: i32,
    /// Present in v3 only.
    pub mip_level_count: Option<i32>,
    pub first_mip_level: i32,
    /// Present in v3 only.
    pub frame_size_bytes: Option<i32>,
    pub frame_count: i32,
    pub pix_width: u32,
    pub pix_height: u32,
}

impl TexMetadata {
    pub fn has_alpha(&self) -> bool {
        (self.flags & TEX_FLAG_ALPHA) != 0
    }
}

/// Effect source record inside `FXDT`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TexEffectSource {
    pub source_type: u32,
    pub source_props: [u8; 64],
    pub pixel_count: i32,
    pub pixels: Vec<u8>,
}

/// Procedural effect definition chunk (`FXDT`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TexEffect {
    pub effect_class: u32,
    /// Present in v4 only.
    pub buffer_width: Option<i32>,
    /// Present in v4 only.
    pub buffer_height: Option<i32>,
    /// Present in v3 only (64 bytes, skipped/opaque).
    pub legacy_props: Option<[u8; 64]>,
    pub sources: Vec<TexEffectSource>,
}

impl TexEffect {
    /// Returns true if `effect_class` belongs to the Water family (0..=3).
    pub fn is_water(&self) -> bool {
        self.effect_class <= 3
    }

    /// Computes one simulation buffer size in bytes (`buf_bytes`) for v4 textures.
    pub fn v4_buffer_bytes(&self, err_offset: usize) -> Result<usize> {
        let bw = self
            .buffer_width
            .ok_or_else(|| Error::new(err_offset, "missing v4 effect buffer_width"))?;
        let bh = self
            .buffer_height
            .ok_or_else(|| Error::new(err_offset, "missing v4 effect buffer_height"))?;
        if bw < 0 || bh < 0 {
            return Err(Error::new(
                err_offset,
                format!("negative effect buffer dimensions: {bw}x{bh}"),
            ));
        }
        let bw = bw as usize;
        let bh = bh as usize;
        match self.effect_class {
            0..=3 => bh
                .checked_add(2)
                .and_then(|h| bw.checked_mul(h))
                .and_then(|n| n.checked_mul(2))
                .ok_or_else(|| Error::new(err_offset, "water effect buffer size overflow")),
            4..=10 => bw
                .checked_mul(bh)
                .ok_or_else(|| Error::new(err_offset, "fire/plasma effect buffer size overflow")),
            other => Err(Error::new(
                err_offset,
                format!("unknown effect_class preset: {other}"),
            )),
        }
    }
}

/// Parsed Serious Engine 1 `.tex` file (version 3 or 4).
#[derive(Debug, Clone, PartialEq)]
pub struct TexFile {
    pub version: i32,
    pub meta: Option<TexMetadata>,
    /// Raw pixel payload from `FRMS`, if present.
    pub frames: Option<Vec<u8>>,
    pub anim: Option<AnimData>,
    pub base_texture: Option<String>,
    pub effect: Option<TexEffect>,
    pub has_legacy_fxbf: bool,
    pub effect_buffers: Option<(Vec<u8>, Vec<u8>)>,
    pub stopped_by_sentinel: bool,
    pub bytes_consumed: usize,
}

/// Total mipmap count down to 1x1 / 1xN / Nx1: `floor(log2(min(w, h))) + 1`.
pub fn mipmap_count(w: u32, h: u32) -> u32 {
    let m = w.min(h);
    if m == 0 {
        0
    } else {
        (u32::BITS - 1 - m.leading_zeros()) + 1
    }
}

/// Total pixel count across the first `min(mip_count(w, h), level)` mip levels.
pub fn mipmap_offset_pixels(level: u32, w: u32, h: u32) -> usize {
    let count = mipmap_count(w, h).min(level);
    let mut total: usize = 0;
    let mut mip_pixels: usize = (w as usize).saturating_mul(h as usize);
    for _ in 0..count {
        total = total.saturating_add(mip_pixels);
        mip_pixels >>= 2;
    }
    total
}

impl TexFile {
    /// Parses a complete `.tex` v3 or v4 binary stream.
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);

        r.expect_tag(*b"TVER")?;
        let ver_pos = r.pos();
        let version = r.read_i32()?;
        if version != 3 && version != 4 {
            return Err(r.err_at(
                ver_pos,
                format!("unsupported .tex version {version} (expected 3 or 4)"),
            ));
        }

        let mut meta: Option<TexMetadata> = None;
        let mut frames: Option<Vec<u8>> = None;
        let mut anim: Option<AnimData> = None;
        let mut base_texture: Option<String> = None;
        let mut effect: Option<TexEffect> = None;
        let mut has_legacy_fxbf = false;
        let mut effect_buffers: Option<(Vec<u8>, Vec<u8>)> = None;
        let mut stopped_by_sentinel = false;

        while !r.is_eof() {
            let tag_pos = r.pos();
            let tag = r.read_tag()?;

            match &tag {
                b"    " => {
                    stopped_by_sentinel = true;
                    break;
                }
                b"TDAT" => {
                    let flags = r.read_u32()?;
                    let mex_width = r.read_i32()?;
                    let mex_height = r.read_i32()?;
                    let fine_mip_levels = r.read_i32()?;
                    let mip_level_count = if version == 3 {
                        Some(r.read_i32()?)
                    } else {
                        None
                    };
                    let first_mip_level = r.read_i32()?;
                    let frame_size_bytes = if version == 3 {
                        Some(r.read_i32()?)
                    } else {
                        None
                    };
                    let frame_count = r.read_i32()?;

                    if mex_width < 0 || mex_height < 0 {
                        return Err(r.err_at(
                            tag_pos,
                            format!("negative mexel dimensions: {mex_width}x{mex_height}"),
                        ));
                    }
                    if !(0..32).contains(&first_mip_level) {
                        return Err(r.err_at(
                            tag_pos,
                            format!("invalid first_mip_level: {first_mip_level}"),
                        ));
                    }
                    if frame_count < 0 {
                        return Err(
                            r.err_at(tag_pos, format!("negative frame_count: {frame_count}"))
                        );
                    }
                    if let Some(fsb) = frame_size_bytes {
                        if fsb < 0 {
                            return Err(
                                r.err_at(tag_pos, format!("negative v3 frame_size_bytes: {fsb}"))
                            );
                        }
                    }

                    let pix_width = (mex_width as u32) >> (first_mip_level as u32);
                    let pix_height = (mex_height as u32) >> (first_mip_level as u32);

                    meta = Some(TexMetadata {
                        flags,
                        mex_width,
                        mex_height,
                        fine_mip_levels,
                        mip_level_count,
                        first_mip_level,
                        frame_size_bytes,
                        frame_count,
                        pix_width,
                        pix_height,
                    });
                }
                b"FRMS" => {
                    let m = meta
                        .as_ref()
                        .ok_or_else(|| r.err_at(tag_pos, "FRMS chunk encountered before TDAT"))?;
                    let total_bytes = if version == 4 {
                        let bpp: usize = if m.has_alpha() { 4 } else { 3 };
                        (m.pix_width as usize)
                            .checked_mul(m.pix_height as usize)
                            .and_then(|n| n.checked_mul(bpp))
                            .and_then(|n| n.checked_mul(m.frame_count as usize))
                            .ok_or_else(|| r.err_at(tag_pos, "FRMS v4 byte size overflow"))?
                    } else {
                        let fsb = m.frame_size_bytes.unwrap_or(0) as usize;
                        fsb.checked_mul(m.frame_count as usize)
                            .ok_or_else(|| r.err_at(tag_pos, "FRMS v3 byte size overflow"))?
                    };
                    let raw = r.read_bytes(total_bytes)?;
                    frames = Some(raw.to_vec());
                }
                b"ANIM" => {
                    anim = Some(read_anim_data(&mut r)?);
                }
                b"BAST" => {
                    base_texture = Some(r.read_dfnm()?);
                }
                b"FXDT" => {
                    let effect_class = r.read_u32()?;
                    let (buffer_width, buffer_height, legacy_props) = if version == 4 {
                        (Some(r.read_i32()?), Some(r.read_i32()?), None)
                    } else {
                        (None, None, Some(r.read_array::<64>()?))
                    };
                    let sc_pos = r.pos();
                    let source_count = r.read_i32()?;
                    if source_count < 0 {
                        return Err(r.err_at(
                            sc_pos,
                            format!("negative FXDT source_count: {source_count}"),
                        ));
                    }
                    let mut sources = Vec::with_capacity(source_count as usize);
                    for i in 0..source_count {
                        let source_type = r.read_u32()?;
                        let source_props = r.read_array::<64>()?;
                        let pc_pos = r.pos();
                        let pixel_count = r.read_i32()?;
                        if pixel_count < 0 {
                            return Err(r.err_at(
                                pc_pos,
                                format!("negative FXDT pixel_count {pixel_count} in source {i}"),
                            ));
                        }
                        let byte_len = (pixel_count as usize)
                            .checked_mul(8)
                            .ok_or_else(|| r.err_at(pc_pos, "FXDT pixels byte size overflow"))?;
                        let pixels = if pixel_count > 0 {
                            r.read_bytes(byte_len)?.to_vec()
                        } else {
                            Vec::new()
                        };
                        sources.push(TexEffectSource {
                            source_type,
                            source_props,
                            pixel_count,
                            pixels,
                        });
                    }
                    effect = Some(TexEffect {
                        effect_class,
                        buffer_width,
                        buffer_height,
                        legacy_props,
                        sources,
                    });
                }
                b"FXBF" => {
                    has_legacy_fxbf = true;
                    let skip_bytes = if version == 3 {
                        let m = meta.as_ref().ok_or_else(|| {
                            r.err_at(tag_pos, "FXBF chunk encountered before TDAT in v3")
                        })?;
                        (m.pix_width as usize)
                            .checked_mul(m.pix_height as usize)
                            .and_then(|n| n.checked_mul(4))
                            .ok_or_else(|| r.err_at(tag_pos, "FXBF v3 skip size overflow"))?
                    } else {
                        let fx = effect.as_ref().ok_or_else(|| {
                            r.err_at(tag_pos, "FXBF chunk encountered before FXDT in v4")
                        })?;
                        let buf_bytes = fx.v4_buffer_bytes(tag_pos)?;
                        let mult = if fx.is_water() { 4 } else { 2 };
                        buf_bytes
                            .checked_mul(mult)
                            .ok_or_else(|| r.err_at(tag_pos, "FXBF v4 skip size overflow"))?
                    };
                    r.skip(skip_bytes)?;
                }
                b"FXB2" => {
                    let fx = effect
                        .as_ref()
                        .ok_or_else(|| r.err_at(tag_pos, "FXB2 chunk encountered before FXDT"))?;
                    let buf_bytes = fx.v4_buffer_bytes(tag_pos)?;
                    let buf1 = r.read_bytes(buf_bytes)?.to_vec();
                    let buf2 = r.read_bytes(buf_bytes)?.to_vec();
                    effect_buffers = Some((buf1, buf2));
                }
                b"DTLT" => {
                    let _discarded = r.read_dfnm()?;
                }
                _ => {
                    return Err(r.err_at(
                        tag_pos,
                        format!("unrecognized .tex chunk tag {}", format_tag(tag)),
                    ));
                }
            }
        }

        if !r.is_eof() {
            return Err(r.err(format!(
                "unexpected trailing bytes after sentinel: {} remaining",
                r.remaining()
            )));
        }

        Ok(Self {
            version,
            meta,
            frames,
            anim,
            base_texture,
            effect,
            has_legacy_fxbf,
            effect_buffers,
            stopped_by_sentinel,
            bytes_consumed: r.pos(),
        })
    }

    /// Returns true if this texture is a procedural/effect texture.
    pub fn is_effect(&self) -> bool {
        self.effect.is_some()
    }

    /// Decodes mip level 0 of `frame_index` to tightly packed RGBA8 (`[R, G, B, A]`).
    /// Returns `Ok(None)` for procedural/effect textures without static pixel frames.
    pub fn decode_mip0_rgba(&self, frame_index: usize) -> Result<Option<(u32, u32, Vec<u8>)>> {
        let Some(m) = self.meta.as_ref() else {
            return Ok(None);
        };
        let Some(raw) = self.frames.as_ref() else {
            return Ok(None);
        };
        if m.frame_count == 0 {
            return Ok(None);
        }
        if frame_index >= m.frame_count as usize {
            return Err(Error::new(
                0,
                format!(
                    "frame_index {frame_index} out of range (frame_count = {})",
                    m.frame_count
                ),
            ));
        }

        let w = m.pix_width;
        let h = m.pix_height;
        let pixel_count = (w as usize)
            .checked_mul(h as usize)
            .ok_or_else(|| Error::new(0, "pixel count overflow"))?;
        let rgba_len = pixel_count
            .checked_mul(4)
            .ok_or_else(|| Error::new(0, "RGBA buffer length overflow"))?;

        if self.version == 4 {
            if m.has_alpha() {
                let frame_bytes = rgba_len;
                let start = frame_index * frame_bytes;
                let end = start + frame_bytes;
                let slice = raw
                    .get(start..end)
                    .ok_or_else(|| Error::new(start, "FRMS v4 RGBA buffer truncated for frame"))?;
                Ok(Some((w, h, slice.to_vec())))
            } else {
                let frame_bytes = pixel_count
                    .checked_mul(3)
                    .ok_or_else(|| Error::new(0, "RGB buffer length overflow"))?;
                let start = frame_index * frame_bytes;
                let end = start + frame_bytes;
                let slice = raw
                    .get(start..end)
                    .ok_or_else(|| Error::new(start, "FRMS v4 RGB buffer truncated for frame"))?;
                let mut out = Vec::with_capacity(rgba_len);
                for px in slice.as_chunks::<3>().0 {
                    out.push(px[0]);
                    out.push(px[1]);
                    out.push(px[2]);
                    out.push(0xFF);
                }
                Ok(Some((w, h, out)))
            }
        } else {
            // Version 3: 16-bit packed texels with full mip chain stride.
            let frame_pixels_with_mips = mipmap_offset_pixels(15, w, h);
            let frame_start_word = frame_index
                .checked_mul(frame_pixels_with_mips)
                .ok_or_else(|| Error::new(0, "v3 frame_start_word overflow"))?;
            let start_byte = frame_start_word
                .checked_mul(2)
                .ok_or_else(|| Error::new(0, "v3 frame byte offset overflow"))?;
            let mip0_bytes = pixel_count
                .checked_mul(2)
                .ok_or_else(|| Error::new(0, "v3 mip0 byte length overflow"))?;
            let end_byte = start_byte
                .checked_add(mip0_bytes)
                .ok_or_else(|| Error::new(0, "v3 mip0 end offset overflow"))?;
            let slice = raw.get(start_byte..end_byte).ok_or_else(|| {
                Error::new(
                    start_byte,
                    format!(
                        "FRMS v3 buffer too short for frame {frame_index} mip0 (need {end_byte}, have {})",
                        raw.len()
                    ),
                )
            })?;

            let mut out = Vec::with_capacity(rgba_len);
            if m.has_alpha() {
                // RGBA4444
                for bytes in slice.as_chunks::<2>().0 {
                    let word = u16::from_le_bytes([bytes[0], bytes[1]]);
                    let r = (word & 0xF000) >> 8;
                    let g = (word & 0x0F00) >> 4;
                    let b = word & 0x00F0;
                    let a = (word & 0x000F) << 4;
                    out.push((r | (r >> 4)) as u8);
                    out.push((g | (g >> 4)) as u8);
                    out.push((b | (b >> 4)) as u8);
                    out.push((a | (a >> 4)) as u8);
                }
            } else {
                // RGB555x1
                for bytes in slice.as_chunks::<2>().0 {
                    let word = u16::from_le_bytes([bytes[0], bytes[1]]);
                    let r = (word & 0xF800) >> 8;
                    let g = (word & 0x07C0) >> 3;
                    let b = (word & 0x003E) << 2;
                    out.push((r | (r >> 5)) as u8);
                    out.push((g | (g >> 5)) as u8);
                    out.push((b | (b >> 5)) as u8);
                    out.push(0xFF);
                }
            }
            Ok(Some((w, h, out)))
        }
    }
}

/// Pixel format for encoding `.tex` v4 textures.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    Rgb8,
    Rgba8,
}

impl PixelFormat {
    pub fn bytes_per_pixel(self) -> usize {
        match self {
            PixelFormat::Rgb8 => 3,
            PixelFormat::Rgba8 => 4,
        }
    }
}

/// Options controlling `.tex` v4 encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TexEncodeOptions {
    pub prefer_32bit: bool,
    pub include_default_anim: bool,
}

impl Default for TexEncodeOptions {
    fn default() -> Self {
        Self {
            prefer_32bit: true,
            include_default_anim: true,
        }
    }
}

/// Validates power-of-two dimensions and generates the full mipmap chain using
/// a 2x2 box filter down to `1x1` / `1xN` / `Nx1`.
pub fn generate_mipmaps(
    width: u32,
    height: u32,
    pixels: &[u8],
    format: PixelFormat,
) -> Result<Vec<(u32, u32, Vec<u8>)>> {
    if width == 0 || height == 0 {
        return Err(Error::new(
            0,
            format!("texture dimensions must be non-zero, got {width}x{height}"),
        ));
    }
    if !width.is_power_of_two() || !height.is_power_of_two() {
        return Err(Error::new(
            0,
            format!("texture dimensions must be powers of two, got {width}x{height}"),
        ));
    }
    let bpp = format.bytes_per_pixel();
    let expected_len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(bpp))
        .ok_or_else(|| Error::new(0, "pixel buffer size overflow"))?;
    if pixels.len() != expected_len {
        return Err(Error::new(
            0,
            format!(
                "pixel buffer length mismatch for {width}x{height} {format:?}: expected {expected_len}, got {}",
                pixels.len()
            ),
        ));
    }

    let expected_levels = mipmap_count(width, height) as usize;
    let mut levels = Vec::with_capacity(expected_levels);
    levels.push((width, height, pixels.to_vec()));

    let mut cur_w = width;
    let mut cur_h = height;
    while cur_w > 1 && cur_h > 1 {
        let next_w = cur_w / 2;
        let next_h = cur_h / 2;
        let prev = levels
            .last()
            .ok_or_else(|| Error::new(0, "empty mipmap chain"))?
            .2
            .as_slice();
        let mut next = Vec::with_capacity((next_w as usize) * (next_h as usize) * bpp);
        let row_stride = (cur_w as usize) * bpp;

        for y in 0..(next_h as usize) {
            let y0 = y * 2 * row_stride;
            let y1 = y0 + row_stride;
            for x in 0..(next_w as usize) {
                let x0 = x * 2 * bpp;
                let x1 = x0 + bpp;
                for c in 0..bpp {
                    let p00 = prev[y0 + x0 + c] as u32;
                    let p10 = prev[y0 + x1 + c] as u32;
                    let p01 = prev[y1 + x0 + c] as u32;
                    let p11 = prev[y1 + x1 + c] as u32;
                    next.push(((p00 + p10 + p01 + p11 + 2) / 4) as u8);
                }
            }
        }

        levels.push((next_w, next_h, next));
        cur_w = next_w;
        cur_h = next_h;
    }

    debug_assert_eq!(levels.len(), expected_levels);
    Ok(levels)
}

/// Encodes an RGB8 or RGBA8 image into a Build 10000 `.tex` version 4 binary stream.
///
/// Per `TEX-FORMAT.md` §5.1, version 4 stores only mip level 0 in `FRMS`; the engine
/// regenerates smaller mip levels on load. `generate_mipmaps` is still run to validate
/// the power-of-two mip chain and compute `fine_mip_levels`.
pub fn encode_v4(
    width: u32,
    height: u32,
    pixels: &[u8],
    format: PixelFormat,
    opts: TexEncodeOptions,
) -> Result<Vec<u8>> {
    if width > i32::MAX as u32 || height > i32::MAX as u32 {
        return Err(Error::new(
            0,
            format!("texture dimensions exceed i32::MAX: {width}x{height}"),
        ));
    }

    let mips = generate_mipmaps(width, height, pixels, format)?;
    let fine_mip_levels = mips.len() as i32;

    let mut flags = 0u32;
    if format == PixelFormat::Rgba8 {
        flags |= TEX_FLAG_ALPHA;
    }
    if opts.prefer_32bit {
        flags |= TEX_FLAG_PREFER_32BIT;
    }

    let mut w = Writer::with_capacity(64 + mips[0].2.len());
    // TVER header
    w.write_tag(*b"TVER");
    w.write_i32(4);

    // TDAT metadata
    w.write_tag(*b"TDAT");
    w.write_u32(flags);
    w.write_i32(width as i32);
    w.write_i32(height as i32);
    w.write_i32(fine_mip_levels);
    w.write_i32(0); // first_mip_level
    w.write_i32(1); // frame_count

    // FRMS pixel data (mip 0 only in v4)
    w.write_tag(*b"FRMS");
    w.write_bytes(&mips[0].2);

    // Optional default animation table
    if opts.include_default_anim {
        w.write_tag(*b"ANIM");
        let anim = AnimData {
            animations: vec![AnimSequence {
                name: "Default".to_string(),
                secs_per_frame: 0.1,
                frame_indices: vec![0],
            }],
        };
        write_anim_data(&mut w, &anim);
    }

    Ok(w.into_inner())
}

/// Decodes an in-memory PNG image and encodes it as a `.tex` v4 file.
pub fn encode_png_to_v4(png_bytes: &[u8], opts: TexEncodeOptions) -> Result<Vec<u8>> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png_bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|e| Error::new(0, format!("failed to read PNG header: {e}")))?;
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| Error::new(0, format!("failed to decode PNG image: {e}")))?;
    let raw = &buf[..info.buffer_size()];

    match info.color_type {
        png::ColorType::Rgb => encode_v4(info.width, info.height, raw, PixelFormat::Rgb8, opts),
        png::ColorType::Rgba => encode_v4(info.width, info.height, raw, PixelFormat::Rgba8, opts),
        png::ColorType::Grayscale => {
            let mut rgb = Vec::with_capacity(raw.len() * 3);
            for &g in raw {
                rgb.push(g);
                rgb.push(g);
                rgb.push(g);
            }
            encode_v4(info.width, info.height, &rgb, PixelFormat::Rgb8, opts)
        }
        png::ColorType::GrayscaleAlpha => {
            let mut rgba = Vec::with_capacity((raw.len() / 2) * 4);
            for px in raw.as_chunks::<2>().0 {
                rgba.push(px[0]);
                rgba.push(px[0]);
                rgba.push(px[0]);
                rgba.push(px[1]);
            }
            encode_v4(info.width, info.height, &rgba, PixelFormat::Rgba8, opts)
        }
        other => Err(Error::new(
            0,
            format!("unsupported decoded PNG color type: {other:?}"),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_anim(buf: &mut Vec<u8>, name: &str, secs: f32, indices: &[i32]) {
        buf.extend_from_slice(b"ANIM");
        buf.extend_from_slice(b"ADAT");
        buf.extend_from_slice(&1i32.to_le_bytes());
        let mut name_buf = [0u8; 32];
        let nb = name.as_bytes();
        name_buf[..nb.len()].copy_from_slice(nb);
        buf.extend_from_slice(&name_buf);
        buf.extend_from_slice(&secs.to_le_bytes());
        buf.extend_from_slice(&(indices.len() as i32).to_le_bytes());
        for idx in indices {
            buf.extend_from_slice(&idx.to_le_bytes());
        }
    }

    #[test]
    fn test_mipmap_helpers() {
        assert_eq!(mipmap_count(256, 256), 9);
        assert_eq!(mipmap_count(256, 64), 7);
        assert_eq!(mipmap_count(1, 1), 1);
        assert_eq!(mipmap_offset_pixels(15, 4, 4), 16 + 4 + 1);
        assert_eq!(mipmap_offset_pixels(1, 4, 4), 16);
    }

    #[test]
    fn test_tex_v4_opaque_and_alpha() {
        // v4 opaque 2x1
        let mut data = Vec::new();
        data.extend_from_slice(b"TVER");
        data.extend_from_slice(&4i32.to_le_bytes());
        data.extend_from_slice(b"TDAT");
        data.extend_from_slice(&0u32.to_le_bytes()); // flags
        data.extend_from_slice(&2i32.to_le_bytes()); // mex_w
        data.extend_from_slice(&1i32.to_le_bytes()); // mex_h
        data.extend_from_slice(&1i32.to_le_bytes()); // fine_mip_levels
        data.extend_from_slice(&0i32.to_le_bytes()); // first_mip_level
        data.extend_from_slice(&1i32.to_le_bytes()); // frame_count
        data.extend_from_slice(b"FRMS");
        data.extend_from_slice(&[10, 20, 30, 40, 50, 60]);
        push_anim(&mut data, "Default", 0.1, &[0]);

        let tex = TexFile::parse(&data).unwrap();
        assert_eq!(tex.version, 4);
        let (w, h, rgba) = tex.decode_mip0_rgba(0).unwrap().unwrap();
        assert_eq!((w, h), (2, 1));
        assert_eq!(rgba, vec![10, 20, 30, 255, 40, 50, 60, 255]);

        // v4 alpha 1x1 with DTLT and sentinel
        let mut data2 = Vec::new();
        data2.extend_from_slice(b"TVER");
        data2.extend_from_slice(&4i32.to_le_bytes());
        data2.extend_from_slice(b"TDAT");
        data2.extend_from_slice(&TEX_FLAG_ALPHA.to_le_bytes());
        data2.extend_from_slice(&2i32.to_le_bytes()); // mex_w
        data2.extend_from_slice(&2i32.to_le_bytes()); // mex_h
        data2.extend_from_slice(&1i32.to_le_bytes());
        data2.extend_from_slice(&1i32.to_le_bytes()); // first_mip_level => 1x1
        data2.extend_from_slice(&1i32.to_le_bytes());
        data2.extend_from_slice(b"FRMS");
        data2.extend_from_slice(&[1, 2, 3, 4]);
        data2.extend_from_slice(b"DTLT");
        data2.extend_from_slice(b"DFNM");
        data2.extend_from_slice(&0i32.to_le_bytes());
        data2.extend_from_slice(b"    ");

        let tex2 = TexFile::parse(&data2).unwrap();
        assert!(tex2.stopped_by_sentinel);
        let (w2, h2, rgba2) = tex2.decode_mip0_rgba(0).unwrap().unwrap();
        assert_eq!((w2, h2), (1, 1));
        assert_eq!(rgba2, vec![1, 2, 3, 4]);
    }

    #[test]
    fn test_tex_v3_rgb555_and_rgba4444() {
        // v3 opaque 2x2 (mip chain = 4 + 1 = 5 words = 10 bytes per frame)
        let mut data = Vec::new();
        data.extend_from_slice(b"TVER");
        data.extend_from_slice(&3i32.to_le_bytes());
        data.extend_from_slice(b"TDAT");
        data.extend_from_slice(&0u32.to_le_bytes());
        data.extend_from_slice(&2i32.to_le_bytes());
        data.extend_from_slice(&2i32.to_le_bytes());
        data.extend_from_slice(&1i32.to_le_bytes()); // fine_mip_levels
        data.extend_from_slice(&2i32.to_le_bytes()); // mip_level_count (v3)
        data.extend_from_slice(&0i32.to_le_bytes()); // first_mip_level
        data.extend_from_slice(&10i32.to_le_bytes()); // frame_size_bytes (v3)
        data.extend_from_slice(&1i32.to_le_bytes()); // frame_count
        data.extend_from_slice(b"FRMS");
        let words: [u16; 5] = [0xF800, 0x07C0, 0x003E, 0x0000, 0xFFFF];
        for w in words {
            data.extend_from_slice(&w.to_le_bytes());
        }

        let tex = TexFile::parse(&data).unwrap();
        let (w, h, rgba) = tex.decode_mip0_rgba(0).unwrap().unwrap();
        assert_eq!((w, h), (2, 2));
        assert_eq!(
            rgba,
            vec![255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 0, 0, 0, 255,]
        );

        // v3 RGBA4444 1x1
        let mut data2 = Vec::new();
        data2.extend_from_slice(b"TVER");
        data2.extend_from_slice(&3i32.to_le_bytes());
        data2.extend_from_slice(b"TDAT");
        data2.extend_from_slice(&TEX_FLAG_ALPHA.to_le_bytes());
        data2.extend_from_slice(&1i32.to_le_bytes());
        data2.extend_from_slice(&1i32.to_le_bytes());
        data2.extend_from_slice(&1i32.to_le_bytes());
        data2.extend_from_slice(&1i32.to_le_bytes());
        data2.extend_from_slice(&0i32.to_le_bytes());
        data2.extend_from_slice(&2i32.to_le_bytes());
        data2.extend_from_slice(&1i32.to_le_bytes());
        data2.extend_from_slice(b"FRMS");
        data2.extend_from_slice(&0xF08Au16.to_le_bytes());

        let tex2 = TexFile::parse(&data2).unwrap();
        let (_, _, rgba2) = tex2.decode_mip0_rgba(0).unwrap().unwrap();
        assert_eq!(rgba2, vec![0xFF, 0x00, 0x88, 0xAA]);
    }

    #[test]
    fn test_tex_v4_effect_water_and_fxb2() {
        let mut data = Vec::new();
        data.extend_from_slice(b"TVER");
        data.extend_from_slice(&4i32.to_le_bytes());
        data.extend_from_slice(b"TDAT");
        data.extend_from_slice(&0u32.to_le_bytes());
        data.extend_from_slice(&4i32.to_le_bytes());
        data.extend_from_slice(&4i32.to_le_bytes());
        data.extend_from_slice(&1i32.to_le_bytes());
        data.extend_from_slice(&0i32.to_le_bytes());
        data.extend_from_slice(&0i32.to_le_bytes()); // 0 static frames
        data.extend_from_slice(b"FXDT");
        data.extend_from_slice(&1u32.to_le_bytes()); // Water Medium
        data.extend_from_slice(&4i32.to_le_bytes()); // buffer_width
        data.extend_from_slice(&4i32.to_le_bytes()); // buffer_height
        data.extend_from_slice(&0i32.to_le_bytes()); // source_count
        data.extend_from_slice(b"FXB2");
        // Water buf_bytes = 4 * (4 + 2) * 2 = 48; two buffers = 96
        data.extend_from_slice(&[0u8; 96]);
        data.extend_from_slice(b"BAST");
        data.extend_from_slice(b"DFNM");
        data.extend_from_slice(&8i32.to_le_bytes());
        data.extend_from_slice(b"base.tex");

        let tex = TexFile::parse(&data).unwrap();
        assert!(tex.is_effect());
        assert_eq!(tex.base_texture.as_deref(), Some("base.tex"));
        assert_eq!(tex.decode_mip0_rgba(0).unwrap(), None);
    }

    #[test]
    fn test_generate_mipmaps_box_filter() {
        // 4x4 RGB8 image with 4 solid quadrants:
        // TL=(200,0,0) TR=(0,200,0)
        // BL=(0,0,200) BR=(200,200,200)
        let mut pixels = Vec::with_capacity(4 * 4 * 3);
        for y in 0..4 {
            for x in 0..4 {
                let c = match (y < 2, x < 2) {
                    (true, true) => [200, 0, 0],
                    (true, false) => [0, 200, 0],
                    (false, true) => [0, 0, 200],
                    (false, false) => [200, 200, 200],
                };
                pixels.extend_from_slice(&c);
            }
        }
        let mips = generate_mipmaps(4, 4, &pixels, PixelFormat::Rgb8).unwrap();
        assert_eq!(mips.len(), 3);
        assert_eq!((mips[0].0, mips[0].1), (4, 4));
        assert_eq!((mips[1].0, mips[1].1), (2, 2));
        assert_eq!(
            mips[1].2,
            vec![200, 0, 0, 0, 200, 0, 0, 0, 200, 200, 200, 200,]
        );
        assert_eq!((mips[2].0, mips[2].1), (1, 1));
        assert_eq!(mips[2].2, vec![100, 100, 100]);
    }

    #[test]
    fn test_encode_v4_validation_errors() {
        assert!(encode_v4(
            3,
            4,
            &[0u8; 3 * 4 * 3],
            PixelFormat::Rgb8,
            TexEncodeOptions::default()
        )
        .is_err());
        assert!(encode_v4(
            4,
            6,
            &[0u8; 4 * 6 * 4],
            PixelFormat::Rgba8,
            TexEncodeOptions::default()
        )
        .is_err());
        assert!(encode_v4(0, 4, &[], PixelFormat::Rgb8, TexEncodeOptions::default()).is_err());
        assert!(encode_v4(
            4,
            4,
            &[0u8; 10],
            PixelFormat::Rgba8,
            TexEncodeOptions::default()
        )
        .is_err());
    }

    #[test]
    fn test_encode_v4_round_trip_rgb_and_rgba() {
        // 4x2 RGB8
        let mut rgb = Vec::with_capacity(4 * 2 * 3);
        for i in 0..8u8 {
            rgb.extend_from_slice(&[i * 30, 255 - i * 20, i * 10]);
        }
        let encoded_rgb =
            encode_v4(4, 2, &rgb, PixelFormat::Rgb8, TexEncodeOptions::default()).unwrap();
        let parsed_rgb = TexFile::parse(&encoded_rgb).unwrap();
        assert_eq!(parsed_rgb.version, 4);
        assert_eq!(parsed_rgb.bytes_consumed, encoded_rgb.len());
        let meta = parsed_rgb.meta.as_ref().unwrap();
        assert_eq!(meta.pix_width, 4);
        assert_eq!(meta.pix_height, 2);
        assert_eq!(meta.fine_mip_levels, mipmap_count(4, 2) as i32);
        assert!(!meta.has_alpha());
        assert_ne!(meta.flags & TEX_FLAG_PREFER_32BIT, 0);
        assert_eq!(
            parsed_rgb.anim.as_ref().unwrap().animations[0].name,
            "Default"
        );
        let (w, h, rgba_out) = parsed_rgb.decode_mip0_rgba(0).unwrap().unwrap();
        assert_eq!((w, h), (4, 2));
        for (i, px) in rgba_out.as_chunks::<4>().0.iter().enumerate() {
            assert_eq!(&px[..3], &rgb[i * 3..i * 3 + 3]);
            assert_eq!(px[3], 255);
        }

        // 2x2 RGBA8 without anim or prefer_32bit
        let rgba = vec![
            10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120, 130, 140, 150, 160,
        ];
        let opts = TexEncodeOptions {
            prefer_32bit: false,
            include_default_anim: false,
        };
        let encoded_rgba = encode_v4(2, 2, &rgba, PixelFormat::Rgba8, opts).unwrap();
        let parsed_rgba = TexFile::parse(&encoded_rgba).unwrap();
        assert_eq!(parsed_rgba.bytes_consumed, encoded_rgba.len());
        assert!(parsed_rgba.anim.is_none());
        let meta2 = parsed_rgba.meta.as_ref().unwrap();
        assert!(meta2.has_alpha());
        assert_eq!(meta2.flags & TEX_FLAG_PREFER_32BIT, 0);
        let (w2, h2, rgba2_out) = parsed_rgba.decode_mip0_rgba(0).unwrap().unwrap();
        assert_eq!((w2, h2), (2, 2));
        assert_eq!(rgba2_out, rgba);
    }

    #[test]
    fn test_encode_png_to_v4_round_trip() {
        let mut pixels = Vec::with_capacity(8 * 8 * 4);
        for y in 0..8u8 {
            for x in 0..8u8 {
                pixels.extend_from_slice(&[x * 32, y * 32, (x ^ y) * 32, 128 + x * 16]);
            }
        }
        let mut png_bytes = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut png_bytes, 8, 8);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().unwrap();
            writer.write_image_data(&pixels).unwrap();
        }

        let tex_bytes = encode_png_to_v4(&png_bytes, TexEncodeOptions::default()).unwrap();
        let parsed = TexFile::parse(&tex_bytes).unwrap();
        let (w, h, rgba) = parsed.decode_mip0_rgba(0).unwrap().unwrap();
        assert_eq!((w, h), (8, 8));
        assert_eq!(rgba, pixels);
    }
}
