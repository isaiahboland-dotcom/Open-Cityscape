use std::fmt::Write as _;

use crate::{format_tag, read_anim_data, AnimData, Error, Reader, Result};

pub use crate::mdl_anim::{
    encode_animated_v10, encode_manifest_to_v10, export_mdl_to_anim_dir,
    load_animated_input_from_manifest, AnimatedMdlInput, MdlManifest, SurfaceSpec,
};
pub use crate::mdl_encode::{
    encode_mesh_v10, encode_static_v10, parse_obj, parse_obj_positions, MdlEncodeOptions, ObjMesh,
};

/// Model flag bit: 16-bit vertex compression (`AV16`/`AV17` instead of `AFVX`).
pub const MDL_FLAG_16BIT_VERTICES: u32 = 0x0000_0010;

/// Supported Serious Engine 1 `.mdl` format versions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum MdlVersion {
    V007,
    V008,
    V009,
    V010,
}

impl MdlVersion {
    pub fn as_str(self) -> &'static str {
        match self {
            MdlVersion::V007 => "V007",
            MdlVersion::V008 => "V008",
            MdlVersion::V009 => "V009",
            MdlVersion::V010 => "V010",
        }
    }
}

/// Frame vertex encoding format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FrameVertexFormat {
    Afvx,
    Av16,
    Av17,
}

impl FrameVertexFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            FrameVertexFormat::Afvx => "AFVX",
            FrameVertexFormat::Av16 => "AV16",
            FrameVertexFormat::Av17 => "AV17",
        }
    }
}

/// Unpacked-agnostic compressed frame vertex record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameVertex {
    pub x: i16,
    pub y: i16,
    pub z: i16,
    /// For `AFVX`/`AV16`, index into the 256-entry Gouraud table.
    /// For `AV17`, quantized heading angle byte.
    pub norm_a: u8,
    /// For `AV17`, quantized pitch angle byte. For `AFVX`/`AV16`, 0 / padding.
    pub norm_b: u8,
}

/// Axis-aligned bounding box (`bbox_f32`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BBox {
    pub min: [f32; 3],
    pub max: [f32; 3],
}

/// Polygon encoding tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolygonFormat {
    Mdp2,
    Mdpl,
}

/// Single polygon inside a mip model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Polygon {
    pub format: PolygonFormat,
    /// Pairs of `(model_vertex_index, tex_vertex_index)`.
    pub vertices: Vec<(i32, i32)>,
    pub render_flags: u32,
    pub color_alpha: u32,
    pub surface_index: i32,
}

/// Texture vertex inside a mip model.
#[derive(Debug, Clone, PartialEq)]
pub struct TexVertex {
    pub uvw: [f32; 3],
    pub uv_mex: [i32; 2],
    pub done_or_srf_vx: i32,
    pub model_vertex_index: i32,
    pub tangent_u: [f32; 3],
    pub tangent_v: [f32; 3],
}

/// Surface mapping record inside a mip model.
#[derive(Debug, Clone, PartialEq)]
pub struct Surface {
    pub name: String,
    pub offset_2d: [f32; 3],
    pub hpb: [f32; 3],
    pub zoom: f32,
    pub shading_type: i32,
    pub translucency_type: i32,
    pub rendering_flags: u32,
    pub poly_indices: Vec<i32>,
    pub tvx_indices: Vec<i32>,
    pub surface_color: u32,
    /// V010 only fields.
    pub col_diffuse: Option<u32>,
    pub col_reflections: Option<u32>,
    pub col_specular: Option<u32>,
    pub col_bump: Option<u32>,
    pub on_color_mask: Option<u32>,
    pub off_color_mask: Option<u32>,
}

/// Single LOD mip model.
#[derive(Debug, Clone, PartialEq)]
pub struct MipModel {
    pub polygons: Vec<Polygon>,
    pub tex_vertices: Vec<TexVertex>,
    pub tex_vertex_tag: [u8; 4],
    pub surfaces: Vec<Surface>,
    pub mip_flags: u32,
    pub patch_occupied_polys: Vec<Vec<i32>>,
}

/// Texture patch entry.
#[derive(Debug, Clone, PartialEq)]
pub struct Patch {
    pub name: String,
    pub texture_file: String,
    pub mex_position: [i32; 2],
    pub stretch: f32,
}

/// Named collision box.
#[derive(Debug, Clone, PartialEq)]
pub struct CollisionBox {
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub name: String,
}

/// Attached model position anchor.
#[derive(Debug, Clone, PartialEq)]
pub struct Attachment {
    pub center_vertex: i32,
    pub front_vertex: i32,
    pub up_vertex: i32,
    pub position: [f32; 3],
    pub angles: [f32; 3],
}

/// Visibility / color bit name entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColorName {
    pub index: i32,
    pub name: String,
}

/// Parsed Serious Engine 1 `.mdl` file (V007–V010).
#[derive(Debug, Clone, PartialEq)]
pub struct MdlFile {
    pub version: MdlVersion,
    pub model_flags: u32,
    pub vertex_count: i32,
    pub frame_count: i32,
    pub vertex_format: FrameVertexFormat,
    /// Frame-major array of length `frame_count * vertex_count`.
    pub frame_vertices: Vec<FrameVertex>,
    pub frame_bboxes: Vec<BBox>,
    pub main_mip_vertices: Vec<[f32; 3]>,
    pub vertex_mip_mask: Vec<u32>,
    pub mip_switch_factors: [f32; 32],
    pub mips: Vec<MipModel>,
    pub patches: Vec<Patch>,
    pub patch_format_legacy_stmk: bool,
    pub mex_width: i32,
    pub mex_height: i32,
    pub shadow_quality: i32,
    pub stretch: [f32; 3],
    pub center: [f32; 3],
    pub collision_boxes: Vec<CollisionBox>,
    pub collide_as_cube: bool,
    pub attachments: Vec<Attachment>,
    pub color_names: Vec<ColorName>,
    pub anim: AnimData,
    pub col_diffuse: Option<u32>,
    pub col_reflections: Option<u32>,
    pub col_specular: Option<u32>,
    pub col_bump: Option<u32>,
    pub bytes_consumed: usize,
}

impl MdlFile {
    /// Parses a complete `.mdl` V007–V010 binary stream to EOF.
    pub fn parse(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);

        // 3.1 Header and Early Flags
        r.expect_tag(*b"MDAT")?;
        let ver_pos = r.pos();
        let ver_tag = r.read_tag()?;
        let version = match &ver_tag {
            b"V007" => MdlVersion::V007,
            b"V008" => MdlVersion::V008,
            b"V009" => MdlVersion::V009,
            b"V010" => MdlVersion::V010,
            _ => {
                return Err(r.err_at(
                    ver_pos,
                    format!(
                        "unsupported .mdl version {} (expected V007..V010)",
                        format_tag(ver_tag)
                    ),
                ));
            }
        };

        let mut model_flags = if version != MdlVersion::V007 {
            r.read_u32()?
        } else {
            0
        };

        let vertex_count = r.read_sized_chunk_i32(*b"IVTX")?;
        if vertex_count < 0 {
            return Err(r.err(format!("negative vertex_count: {vertex_count}")));
        }
        let frame_count = r.read_sized_chunk_i32(*b"IFRM")?;
        if frame_count < 0 {
            return Err(r.err(format!("negative frame_count: {frame_count}")));
        }

        let total_verts = (vertex_count as usize)
            .checked_mul(frame_count as usize)
            .ok_or_else(|| r.err("vertex_count * frame_count overflow"))?;

        // 3.2 Frame Vertex Array
        let (vertex_format, frame_vertices) = if (model_flags & MDL_FLAG_16BIT_VERTICES) != 0 {
            let tag_pos = r.pos();
            let peek = r
                .peek_tag()
                .ok_or_else(|| r.err("unexpected EOF before AV16/AV17 chunk"))?;
            match &peek {
                b"AV16" => {
                    r.expect_tag(*b"AV16")?;
                    let size_pos = r.pos();
                    let size = r.read_u32()? as usize;
                    let expected = total_verts
                        .checked_mul(8)
                        .ok_or_else(|| r.err_at(size_pos, "AV16 byte size overflow"))?;
                    if size != expected {
                        return Err(r.err_at(
                            size_pos,
                            format!("AV16 payload size mismatch: expected {expected}, got {size}"),
                        ));
                    }
                    let mut verts = Vec::with_capacity(total_verts);
                    for _ in 0..total_verts {
                        let x = r.read_i16()?;
                        let y = r.read_i16()?;
                        let z = r.read_i16()?;
                        let norm_a = r.read_u8()?;
                        let _pad = r.read_u8()?;
                        verts.push(FrameVertex {
                            x,
                            y,
                            z,
                            norm_a,
                            norm_b: 0,
                        });
                    }
                    (FrameVertexFormat::Av16, verts)
                }
                b"AV17" => {
                    let size_pos = r.pos();
                    let size = r.read_sized_chunk_header(*b"AV17")?;
                    let expected = total_verts
                        .checked_mul(8)
                        .ok_or_else(|| r.err_at(size_pos, "AV17 byte size overflow"))?;
                    if size != expected {
                        return Err(r.err_at(
                            size_pos,
                            format!("AV17 payload size mismatch: expected {expected}, got {size}"),
                        ));
                    }
                    let mut verts = Vec::with_capacity(total_verts);
                    for _ in 0..total_verts {
                        let x = r.read_i16()?;
                        let y = r.read_i16()?;
                        let z = r.read_i16()?;
                        let norm_a = r.read_u8()?;
                        let norm_b = r.read_u8()?;
                        verts.push(FrameVertex {
                            x,
                            y,
                            z,
                            norm_a,
                            norm_b,
                        });
                    }
                    (FrameVertexFormat::Av17, verts)
                }
                _ => {
                    return Err(r.err_at(
                        tag_pos,
                        format!(
                            "expected AV16 or AV17 for 16-bit vertices, got {}",
                            format_tag(peek)
                        ),
                    ));
                }
            }
        } else {
            let size_pos = r.pos();
            let size = r.read_sized_chunk_header(*b"AFVX")?;
            let expected = total_verts
                .checked_mul(4)
                .ok_or_else(|| r.err_at(size_pos, "AFVX byte size overflow"))?;
            if size != expected {
                return Err(r.err_at(
                    size_pos,
                    format!("AFVX payload size mismatch: expected {expected}, got {size}"),
                ));
            }
            let mut verts = Vec::with_capacity(total_verts);
            for _ in 0..total_verts {
                let x = r.read_i8()? as i16;
                let y = r.read_i8()? as i16;
                let z = r.read_i8()? as i16;
                let norm_a = r.read_u8()?;
                verts.push(FrameVertex {
                    x,
                    y,
                    z,
                    norm_a,
                    norm_b: 0,
                });
            }
            (FrameVertexFormat::Afvx, verts)
        };

        // 3.3 Frame Info, Reference Vertices, Mip Masks, and Mip Header
        let afin_pos = r.pos();
        let afin_size = r.read_sized_chunk_header(*b"AFIN")?;
        let afin_expected = (frame_count as usize)
            .checked_mul(24)
            .ok_or_else(|| r.err_at(afin_pos, "AFIN byte size overflow"))?;
        if afin_size != afin_expected {
            return Err(r.err_at(
                afin_pos,
                format!("AFIN payload size mismatch: expected {afin_expected}, got {afin_size}"),
            ));
        }
        let mut frame_bboxes = Vec::with_capacity(frame_count as usize);
        for _ in 0..frame_count {
            frame_bboxes.push(BBox {
                min: r.read_vec3_f32()?,
                max: r.read_vec3_f32()?,
            });
        }

        let ammv_pos = r.pos();
        let ammv_size = r.read_sized_chunk_header(*b"AMMV")?;
        let ammv_expected = (vertex_count as usize)
            .checked_mul(12)
            .ok_or_else(|| r.err_at(ammv_pos, "AMMV byte size overflow"))?;
        if ammv_size != ammv_expected {
            return Err(r.err_at(
                ammv_pos,
                format!("AMMV payload size mismatch: expected {ammv_expected}, got {ammv_size}"),
            ));
        }
        let mut main_mip_vertices = Vec::with_capacity(vertex_count as usize);
        for _ in 0..vertex_count {
            main_mip_vertices.push(r.read_vec3_f32()?);
        }

        let avmk_pos = r.pos();
        let avmk_size = r.read_sized_chunk_header(*b"AVMK")?;
        let avmk_expected = (vertex_count as usize)
            .checked_mul(4)
            .ok_or_else(|| r.err_at(avmk_pos, "AVMK byte size overflow"))?;
        if avmk_size != avmk_expected {
            return Err(r.err_at(
                avmk_pos,
                format!("AVMK payload size mismatch: expected {avmk_expected}, got {avmk_size}"),
            ));
        }
        let mut vertex_mip_mask = Vec::with_capacity(vertex_count as usize);
        for _ in 0..vertex_count {
            vertex_mip_mask.push(r.read_u32()?);
        }

        let mip_count = r.read_sized_chunk_i32(*b"IMIP")?;
        if !(0..=32).contains(&mip_count) {
            return Err(r.err(format!("invalid mip_count: {mip_count} (expected 0..=32)")));
        }

        let fmip_pos = r.pos();
        let fmip_size = r.read_sized_chunk_header(*b"FMIP")?;
        if fmip_size != 128 {
            return Err(r.err_at(
                fmip_pos,
                format!("FMIP payload size mismatch: expected 128, got {fmip_size}"),
            ));
        }
        let mut mip_switch_factors = [0.0f32; 32];
        for f in &mut mip_switch_factors {
            *f = r.read_f32()?;
        }

        // 3.4 Mip Models
        let mut mips = Vec::with_capacity(mip_count as usize);
        for mip_idx in 0..mip_count {
            let polygon_count = r.read_sized_chunk_i32(*b"IPOL")?;
            if polygon_count < 0 {
                return Err(r.err(format!(
                    "negative polygon_count {polygon_count} in mip {mip_idx}"
                )));
            }
            let mut polygons = Vec::with_capacity(polygon_count as usize);
            for poly_idx in 0..polygon_count {
                let ptag_pos = r.pos();
                let ptag = r.read_tag()?;
                match &ptag {
                    b"MDP2" => {
                        let pvc = r.read_i32()?;
                        if pvc < 0 {
                            return Err(r.err_at(
                                ptag_pos,
                                format!("negative poly_vert_count {pvc} in mip {mip_idx} poly {poly_idx}"),
                            ));
                        }
                        let mut vertices = Vec::with_capacity(pvc as usize);
                        for _ in 0..pvc {
                            vertices.push((r.read_i32()?, r.read_i32()?));
                        }
                        let render_flags = r.read_u32()?;
                        let color_alpha = r.read_u32()?;
                        let surface_index = r.read_i32()?;
                        polygons.push(Polygon {
                            format: PolygonFormat::Mdp2,
                            vertices,
                            render_flags,
                            color_alpha,
                            surface_index,
                        });
                    }
                    b"MDPL" => {
                        let pvc = r.read_sized_chunk_i32(*b"IMPV")?;
                        if pvc < 0 {
                            return Err(r.err_at(
                                ptag_pos,
                                format!("negative MDPL poly_vert_count {pvc} in mip {mip_idx} poly {poly_idx}"),
                            ));
                        }
                        let mut vertices = Vec::with_capacity(pvc as usize);
                        for _ in 0..pvc {
                            vertices.push((r.read_i32()?, r.read_i32()?));
                        }
                        let render_flags = r.read_u32()?;
                        let color_alpha = r.read_u32()?;
                        let surface_index = r.read_i32()?;
                        let _legacy_on_color = r.read_u32()?;
                        let _legacy_off_color = r.read_u32()?;
                        polygons.push(Polygon {
                            format: PolygonFormat::Mdpl,
                            vertices,
                            render_flags,
                            color_alpha,
                            surface_index,
                        });
                    }
                    _ => {
                        return Err(r.err_at(
                            ptag_pos,
                            format!(
                                "expected MDP2 or MDPL in mip {mip_idx} poly {poly_idx}, got {}",
                                format_tag(ptag)
                            ),
                        ));
                    }
                }
            }

            // 5.2 Texture Vertices
            let tvx_count = r.read_i32()?;
            if tvx_count < 0 {
                return Err(r.err(format!(
                    "negative tex_vertex_count {tvx_count} in mip {mip_idx}"
                )));
            }
            let tvx_tag_pos = r.pos();
            let tex_vertex_tag = r.read_tag()?;
            let tvx_size = r.read_u32()? as usize;
            let is_txv2 = &tex_vertex_tag == b"TXV2";
            let rec_size = if is_txv2 { 52 } else { 28 };
            let tvx_expected = (tvx_count as usize)
                .checked_mul(rec_size)
                .ok_or_else(|| r.err_at(tvx_tag_pos, "tex_vertex byte size overflow"))?;
            if tvx_size != tvx_expected {
                return Err(r.err_at(
                    tvx_tag_pos,
                    format!(
                        "tex_vertex chunk {} size mismatch in mip {mip_idx}: expected {tvx_expected}, got {tvx_size}",
                        format_tag(tex_vertex_tag)
                    ),
                ));
            }
            let mut tex_vertices = Vec::with_capacity(tvx_count as usize);
            for _ in 0..tvx_count {
                let uvw = r.read_vec3_f32()?;
                let uv_mex = r.read_mex2()?;
                let done_or_srf_vx = r.read_i32()?;
                let model_vertex_index = r.read_i32()?;
                let (tangent_u, tangent_v) = if is_txv2 {
                    (r.read_vec3_f32()?, r.read_vec3_f32()?)
                } else {
                    ([0.0; 3], [0.0; 3])
                };
                tex_vertices.push(TexVertex {
                    uvw,
                    uv_mex,
                    done_or_srf_vx,
                    model_vertex_index,
                    tangent_u,
                    tangent_v,
                });
            }

            // 5.3 Mapping Surfaces
            let surface_count = r.read_i32()?;
            if surface_count < 0 {
                return Err(r.err(format!(
                    "negative surface_count {surface_count} in mip {mip_idx}"
                )));
            }
            let mut surfaces = Vec::with_capacity(surface_count as usize);
            for srf_idx in 0..surface_count {
                let name = r.read_string()?;
                let offset_2d = r.read_vec3_f32()?;
                let hpb = r.read_vec3_f32()?;
                let zoom = r.read_f32()?;
                let shading_type = r.read_i32()?;
                let translucency_type = r.read_i32()?;
                let rendering_flags = r.read_u32()?;

                let pc = r.read_i32()?;
                if pc < 0 {
                    return Err(r.err(format!(
                        "negative surface poly_count {pc} in mip {mip_idx} surface {srf_idx}"
                    )));
                }
                let mut poly_indices = Vec::with_capacity(pc as usize);
                for _ in 0..pc {
                    poly_indices.push(r.read_i32()?);
                }

                let tc = r.read_i32()?;
                if tc < 0 {
                    return Err(r.err(format!(
                        "negative surface tvx_count {tc} in mip {mip_idx} surface {srf_idx}"
                    )));
                }
                let mut tvx_indices = Vec::with_capacity(tc as usize);
                for _ in 0..tc {
                    tvx_indices.push(r.read_i32()?);
                }

                let surface_color = r.read_u32()?;
                let (
                    col_diffuse,
                    col_reflections,
                    col_specular,
                    col_bump,
                    on_color_mask,
                    off_color_mask,
                ) = if version == MdlVersion::V010 {
                    (
                        Some(r.read_u32()?),
                        Some(r.read_u32()?),
                        Some(r.read_u32()?),
                        Some(r.read_u32()?),
                        Some(r.read_u32()?),
                        Some(r.read_u32()?),
                    )
                } else {
                    (None, None, None, None, None, None)
                };

                surfaces.push(Surface {
                    name,
                    offset_2d,
                    hpb,
                    zoom,
                    shading_type,
                    translucency_type,
                    rendering_flags,
                    poly_indices,
                    tvx_indices,
                    surface_color,
                    col_diffuse,
                    col_reflections,
                    col_specular,
                    col_bump,
                    on_color_mask,
                    off_color_mask,
                });
            }

            // 5.4 Mip Flags and Per-Patch Polygons
            let mip_flags = r.read_u32()?;
            let patch_count = r.read_i32()?;
            if patch_count < 0 {
                return Err(r.err(format!(
                    "negative patch_count {patch_count} in mip {mip_idx}"
                )));
            }
            let mut patch_occupied_polys = Vec::with_capacity(patch_count as usize);
            for p_idx in 0..patch_count {
                let occ_count = r.read_i32()?;
                if occ_count < 0 {
                    return Err(r.err(format!(
                        "negative occupied_count {occ_count} in mip {mip_idx} patch {p_idx}"
                    )));
                }
                let mut occ = Vec::with_capacity(occ_count as usize);
                if occ_count > 0 {
                    let ocpl_pos = r.pos();
                    let ocpl_size = r.read_sized_chunk_header(*b"OCPL")?;
                    let expected = (occ_count as usize)
                        .checked_mul(4)
                        .ok_or_else(|| r.err_at(ocpl_pos, "OCPL byte size overflow"))?;
                    if ocpl_size != expected {
                        return Err(r.err_at(
                            ocpl_pos,
                            format!("OCPL size mismatch: expected {expected}, got {ocpl_size}"),
                        ));
                    }
                    for _ in 0..occ_count {
                        occ.push(r.read_i32()?);
                    }
                }
                patch_occupied_polys.push(occ);
            }

            mips.push(MipModel {
                polygons,
                tex_vertices,
                tex_vertex_tag,
                surfaces,
                mip_flags,
                patch_occupied_polys,
            });
        }

        // 3.5 Texture Patches
        let patch_tag_pos = r.pos();
        let patch_tag = r
            .peek_tag()
            .ok_or_else(|| r.err("unexpected EOF before PTC2/STMK"))?;
        let mut patch_format_legacy_stmk = false;
        let mut patches = Vec::with_capacity(32);
        match &patch_tag {
            b"PTC2" => {
                r.expect_tag(*b"PTC2")?;
                for _ in 0..32 {
                    let name = r.read_string()?;
                    let texture_file = r.read_dfnm()?;
                    let mex_position = r.read_mex2()?;
                    let stretch = r.read_f32()?;
                    patches.push(Patch {
                        name,
                        texture_file,
                        mex_position,
                        stretch,
                    });
                }
            }
            b"STMK" => {
                patch_format_legacy_stmk = true;
                let existing_mask = r.read_sized_chunk_u32(*b"STMK")?;
                for i in 0..32 {
                    let texture_file = if (existing_mask & (1u32 << i)) != 0 {
                        r.read_dfnm()?
                    } else {
                        String::new()
                    };
                    patches.push(Patch {
                        name: String::new(),
                        texture_file,
                        mex_position: [0, 0],
                        stretch: 1.0,
                    });
                }
            }
            _ => {
                return Err(r.err_at(
                    patch_tag_pos,
                    format!(
                        "expected PTC2 or STMK patch chunk, got {}",
                        format_tag(patch_tag)
                    ),
                ));
            }
        }

        // 3.6 Mapping Dimensions, Late Flags, Shadow Quality, Stretch, Center
        let mex_width = r.read_sized_chunk_i32(*b"STXW")?;
        let mex_height = r.read_sized_chunk_i32(*b"STXH")?;

        if patch_format_legacy_stmk {
            r.expect_tag(*b"POSS")?;
            let poss_pos = r.pos();
            let poss_size = r.read_u32()? as usize;
            if poss_size != 256 {
                return Err(r.err_at(
                    poss_pos,
                    format!("POSS size mismatch: expected 256, got {poss_size}"),
                ));
            }
            for patch in &mut patches {
                patch.mex_position = r.read_mex2()?;
            }
        }

        if version == MdlVersion::V007 {
            model_flags = r.read_u32()?;
        }

        let shadow_quality = r.read_i32()?;
        let stretch = r.read_vec3_f32()?;
        let center = r.read_vec3_f32()?;

        // 3.7 Collision Boxes
        let cb_count = r.read_i32()?;
        if cb_count < 0 {
            return Err(r.err(format!("negative collision_box_count: {cb_count}")));
        }
        let mut collision_boxes = Vec::with_capacity(cb_count as usize);
        for _ in 0..cb_count {
            let min = r.read_vec3_f32()?;
            let max = r.read_vec3_f32()?;
            let name = r.read_string()?;
            collision_boxes.push(CollisionBox { min, max, name });
        }

        let collide_as_cube = if r.peek_tag() == Some(*b"COLI") {
            r.expect_tag(*b"COLI")?;
            r.read_i32()? != 0
        } else {
            false
        };

        // 3.8 Attached Model Positions
        let attach_count = r.read_i32()?;
        if attach_count < 0 {
            return Err(r.err(format!("negative attach_count: {attach_count}")));
        }
        let mut attachments = Vec::with_capacity(attach_count as usize);
        for _ in 0..attach_count {
            let center_vertex = r.read_i32()?;
            let front_vertex = r.read_i32()?;
            let up_vertex = r.read_i32()?;
            let position = r.read_vec3_f32()?;
            let angles = r.read_vec3_f32()?;
            attachments.push(Attachment {
                center_vertex,
                front_vertex,
                up_vertex,
                position,
                angles,
            });
        }

        // 3.9 Color Names
        let color_name_count = r.read_sized_chunk_i32(*b"ICLN")?;
        if color_name_count < 0 {
            return Err(r.err(format!("negative color_name_count: {color_name_count}")));
        }
        let mut color_names = Vec::with_capacity(color_name_count as usize);
        for _ in 0..color_name_count {
            let index = r.read_i32()?;
            let name = r.read_string()?;
            color_names.push(ColorName { index, name });
        }

        // 3.10 Animation Data (ADAT) — no outer ANIM wrapper in .mdl
        let anim = read_anim_data(&mut r)?;

        // 3.11 Trailing Global Material Colors (EOF)
        let col_diffuse = if version == MdlVersion::V010 {
            Some(r.read_u32()?)
        } else {
            None
        };
        let (col_reflections, col_specular, col_bump) =
            if version == MdlVersion::V009 || version == MdlVersion::V010 {
                (
                    Some(r.read_u32()?),
                    Some(r.read_u32()?),
                    Some(r.read_u32()?),
                )
            } else {
                (None, None, None)
            };

        if !r.is_eof() {
            return Err(r.err(format!(
                "unexpected trailing bytes at EOF: {} remaining (version {})",
                r.remaining(),
                version.as_str()
            )));
        }

        Ok(Self {
            version,
            model_flags,
            vertex_count,
            frame_count,
            vertex_format,
            frame_vertices,
            frame_bboxes,
            main_mip_vertices,
            vertex_mip_mask,
            mip_switch_factors,
            mips,
            patches,
            patch_format_legacy_stmk,
            mex_width,
            mex_height,
            shadow_quality,
            stretch,
            center,
            collision_boxes,
            collide_as_cube,
            attachments,
            color_names,
            anim,
            col_diffuse,
            col_reflections,
            col_specular,
            col_bump,
            bytes_consumed: r.pos(),
        })
    }

    /// Unpacks 3D vertex positions for `frame_index` using model `stretch` and `center`.
    pub fn frame_positions(&self, frame_index: usize) -> Result<Vec<[f32; 3]>> {
        if frame_index >= self.frame_count as usize {
            return Err(Error::new(
                0,
                format!(
                    "frame_index {frame_index} out of range (frame_count = {})",
                    self.frame_count
                ),
            ));
        }
        let vc = self.vertex_count as usize;
        let start = frame_index * vc;
        let end = start + vc;
        let slice = self
            .frame_vertices
            .get(start..end)
            .ok_or_else(|| Error::new(0, format!("frame_vertices missing range {start}..{end}")))?;
        let [sx, sy, sz] = self.stretch;
        let [cx, cy, cz] = self.center;
        let mut out = Vec::with_capacity(vc);
        for v in slice {
            out.push([
                v.x as f32 * sx + cx,
                v.y as f32 * sy + cy,
                v.z as f32 * sz + cz,
            ]);
        }
        Ok(out)
    }

    /// Exports `mip_index` at `frame_index` to Wavefront OBJ text format.
    pub fn to_obj(&self, mip_index: usize, frame_index: usize) -> Result<String> {
        let mip = self.mips.get(mip_index).ok_or_else(|| {
            Error::new(
                0,
                format!(
                    "mip_index {mip_index} out of range (mip_count = {})",
                    self.mips.len()
                ),
            )
        })?;
        let positions = self.frame_positions(frame_index)?;
        let mw = if self.mex_width != 0 {
            self.mex_width as f32
        } else {
            1.0
        };
        let mh = if self.mex_height != 0 {
            self.mex_height as f32
        } else {
            1.0
        };

        let mut out = String::new();
        let _ = writeln!(
            out,
            "# se1-import {} mip={} frame={} verts={} polys={}",
            self.version.as_str(),
            mip_index,
            frame_index,
            positions.len(),
            mip.polygons.len()
        );

        for p in &positions {
            let _ = writeln!(out, "v {:.6} {:.6} {:.6}", p[0], p[1], p[2]);
        }

        for tv in &mip.tex_vertices {
            let u = tv.uv_mex[0] as f32 / mw;
            let v = tv.uv_mex[1] as f32 / mh;
            let _ = writeln!(out, "vt {:.6} {:.6}", u, v);
        }

        let pos_len = positions.len();
        let tv_len = mip.tex_vertices.len();
        let mut last_surface: Option<i32> = None;

        for (poly_idx, poly) in mip.polygons.iter().enumerate() {
            if poly.vertices.len() < 3 {
                continue;
            }
            if last_surface != Some(poly.surface_index) {
                if let Some(srf) = mip.surfaces.get(poly.surface_index as usize) {
                    let _ = writeln!(out, "usemtl {}", srf.name);
                    last_surface = Some(poly.surface_index);
                }
            }
            for i in 2..poly.vertices.len() {
                let tri = [poly.vertices[0], poly.vertices[i - 1], poly.vertices[i]];
                let mut f_parts = [(0usize, 0usize); 3];
                for (k, &(mv, tv)) in tri.iter().enumerate() {
                    if mv < 0 || mv as usize >= pos_len {
                        return Err(Error::new(
                            0,
                            format!(
                                "polygon {poly_idx} references out-of-range model vertex {mv} (count {pos_len})"
                            ),
                        ));
                    }
                    if tv < 0 || tv as usize >= tv_len {
                        return Err(Error::new(
                            0,
                            format!(
                                "polygon {poly_idx} references out-of-range tex vertex {tv} (count {tv_len})"
                            ),
                        ));
                    }
                    f_parts[k] = (mv as usize + 1, tv as usize + 1);
                }
                let _ = writeln!(
                    out,
                    "f {}/{} {}/{} {}/{}",
                    f_parts[0].0,
                    f_parts[0].1,
                    f_parts[1].0,
                    f_parts[1].1,
                    f_parts[2].0,
                    f_parts[2].1
                );
            }
        }

        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_sized_i32(buf: &mut Vec<u8>, tag: &[u8; 4], val: i32) {
        buf.extend_from_slice(tag);
        buf.extend_from_slice(&4i32.to_le_bytes());
        buf.extend_from_slice(&val.to_le_bytes());
    }

    fn push_str(buf: &mut Vec<u8>, s: &str) {
        let b = s.as_bytes();
        buf.extend_from_slice(&(b.len() as i32).to_le_bytes());
        buf.extend_from_slice(b);
    }

    fn push_dfnm(buf: &mut Vec<u8>, s: &str) {
        buf.extend_from_slice(b"DFNM");
        push_str(buf, s);
    }

    fn build_synthetic_mdl(
        version: MdlVersion,
        flags: u32,
        use_av17: bool,
        use_stmk: bool,
    ) -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"MDAT");
        buf.extend_from_slice(version.as_str().as_bytes());
        if version != MdlVersion::V007 {
            buf.extend_from_slice(&flags.to_le_bytes());
        }
        // 3 vertices, 1 frame
        push_sized_i32(&mut buf, b"IVTX", 3);
        push_sized_i32(&mut buf, b"IFRM", 1);

        let is_16bit = version != MdlVersion::V007 && (flags & MDL_FLAG_16BIT_VERTICES) != 0;
        if is_16bit {
            let tag = if use_av17 { b"AV17" } else { b"AV16" };
            buf.extend_from_slice(tag);
            buf.extend_from_slice(&(3u32 * 8).to_le_bytes());
            for (x, y, z) in [(0i16, 0i16, 0i16), (10, 0, 0), (0, 20, 0)] {
                buf.extend_from_slice(&x.to_le_bytes());
                buf.extend_from_slice(&y.to_le_bytes());
                buf.extend_from_slice(&z.to_le_bytes());
                buf.push(1);
                buf.push(2);
            }
        } else {
            buf.extend_from_slice(b"AFVX");
            buf.extend_from_slice(&(3i32 * 4).to_le_bytes());
            for (x, y, z) in [(0i8, 0i8, 0i8), (10, 0, 0), (0, 20, 0)] {
                buf.push(x as u8);
                buf.push(y as u8);
                buf.push(z as u8);
                buf.push(5);
            }
        }

        // AFIN (1 bbox)
        buf.extend_from_slice(b"AFIN");
        buf.extend_from_slice(&24i32.to_le_bytes());
        for v in [0.0f32, 0.0, 0.0, 1.0, 1.0, 1.0] {
            buf.extend_from_slice(&v.to_le_bytes());
        }
        // AMMV (3 vec3)
        buf.extend_from_slice(b"AMMV");
        buf.extend_from_slice(&36i32.to_le_bytes());
        for v in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0] {
            buf.extend_from_slice(&v.to_le_bytes());
        }
        // AVMK (3 u32)
        buf.extend_from_slice(b"AVMK");
        buf.extend_from_slice(&12i32.to_le_bytes());
        for m in [1u32, 1, 1] {
            buf.extend_from_slice(&m.to_le_bytes());
        }
        // IMIP = 1
        push_sized_i32(&mut buf, b"IMIP", 1);
        // FMIP (32 f32)
        buf.extend_from_slice(b"FMIP");
        buf.extend_from_slice(&128i32.to_le_bytes());
        for _ in 0..32 {
            buf.extend_from_slice(&100.0f32.to_le_bytes());
        }

        // Mip 0: 1 triangle
        push_sized_i32(&mut buf, b"IPOL", 1);
        if version == MdlVersion::V007 {
            // Test legacy MDPL
            buf.extend_from_slice(b"MDPL");
            push_sized_i32(&mut buf, b"IMPV", 3);
            for (mv, tv) in [(0i32, 0i32), (1, 1), (2, 2)] {
                buf.extend_from_slice(&mv.to_le_bytes());
                buf.extend_from_slice(&tv.to_le_bytes());
            }
            buf.extend_from_slice(&0u32.to_le_bytes()); // render_flags
            buf.extend_from_slice(&0xFFFFFFFFu32.to_le_bytes()); // color_alpha
            buf.extend_from_slice(&0i32.to_le_bytes()); // surface_index
            buf.extend_from_slice(&0u32.to_le_bytes()); // legacy on
            buf.extend_from_slice(&0u32.to_le_bytes()); // legacy off
        } else {
            // MDP2
            buf.extend_from_slice(b"MDP2");
            buf.extend_from_slice(&3i32.to_le_bytes());
            for (mv, tv) in [(0i32, 0i32), (1, 1), (2, 2)] {
                buf.extend_from_slice(&mv.to_le_bytes());
                buf.extend_from_slice(&tv.to_le_bytes());
            }
            buf.extend_from_slice(&0u32.to_le_bytes());
            buf.extend_from_slice(&0xFFFFFFFFu32.to_le_bytes());
            buf.extend_from_slice(&0i32.to_le_bytes());
        }

        // 3 tex vertices
        buf.extend_from_slice(&3i32.to_le_bytes());
        let is_txv2 = version == MdlVersion::V010;
        if is_txv2 {
            buf.extend_from_slice(b"TXV2");
            buf.extend_from_slice(&(3u32 * 52).to_le_bytes());
        } else {
            buf.extend_from_slice(b"TXVX");
            buf.extend_from_slice(&(3u32 * 28).to_le_bytes());
        }
        for (i, (u, v)) in [(0i32, 0i32), (256, 0), (0, 256)].iter().enumerate() {
            buf.extend_from_slice(&0.0f32.to_le_bytes());
            buf.extend_from_slice(&0.0f32.to_le_bytes());
            buf.extend_from_slice(&0.0f32.to_le_bytes());
            buf.extend_from_slice(&u.to_le_bytes());
            buf.extend_from_slice(&v.to_le_bytes());
            buf.extend_from_slice(&0i32.to_le_bytes());
            buf.extend_from_slice(&(i as i32).to_le_bytes());
            if is_txv2 {
                for _ in 0..6 {
                    buf.extend_from_slice(&0.0f32.to_le_bytes());
                }
            }
        }

        // 1 surface
        buf.extend_from_slice(&1i32.to_le_bytes());
        push_str(&mut buf, "Body");
        for _ in 0..7 {
            buf.extend_from_slice(&0.0f32.to_le_bytes());
        }
        buf.extend_from_slice(&1i32.to_le_bytes()); // shading
        buf.extend_from_slice(&0i32.to_le_bytes()); // translucency
        buf.extend_from_slice(&0u32.to_le_bytes()); // flags
        buf.extend_from_slice(&1i32.to_le_bytes()); // poly_count
        buf.extend_from_slice(&0i32.to_le_bytes()); // poly_index[0]
        buf.extend_from_slice(&3i32.to_le_bytes()); // tvx_count
        for i in 0..3i32 {
            buf.extend_from_slice(&i.to_le_bytes());
        }
        buf.extend_from_slice(&0xFFFFFFFFu32.to_le_bytes()); // surface_color
        if version == MdlVersion::V010 {
            for c in [0x11111111u32, 0x22222222, 0x33333333, 0x44444444, 0, 0] {
                buf.extend_from_slice(&c.to_le_bytes());
            }
        }

        // mip_flags + patch_count = 1 with 1 occupied poly
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&1i32.to_le_bytes());
        buf.extend_from_slice(&1i32.to_le_bytes());
        push_sized_i32(&mut buf, b"OCPL", 0);

        // Patches
        if use_stmk {
            buf.extend_from_slice(b"STMK");
            buf.extend_from_slice(&4i32.to_le_bytes());
            buf.extend_from_slice(&1u32.to_le_bytes()); // bit 0 set
            push_dfnm(&mut buf, "patch0.tex");
        } else {
            buf.extend_from_slice(b"PTC2");
            for _ in 0..32 {
                push_str(&mut buf, "");
                push_dfnm(&mut buf, "");
                buf.extend_from_slice(&0i32.to_le_bytes());
                buf.extend_from_slice(&0i32.to_le_bytes());
                buf.extend_from_slice(&1.0f32.to_le_bytes());
            }
        }

        push_sized_i32(&mut buf, b"STXW", 256);
        push_sized_i32(&mut buf, b"STXH", 256);

        if use_stmk {
            buf.extend_from_slice(b"POSS");
            buf.extend_from_slice(&256u32.to_le_bytes());
            buf.extend_from_slice(&[0u8; 256]);
        }

        if version == MdlVersion::V007 {
            buf.extend_from_slice(&flags.to_le_bytes());
        }

        buf.extend_from_slice(&0i32.to_le_bytes()); // shadow_quality
        for s in [0.5f32, 0.5, 0.5] {
            buf.extend_from_slice(&s.to_le_bytes()); // stretch
        }
        for c in [1.0f32, 2.0, 3.0] {
            buf.extend_from_slice(&c.to_le_bytes()); // center
        }

        // 1 collision box + optional COLI
        buf.extend_from_slice(&1i32.to_le_bytes());
        for v in [-1.0f32, -1.0, -1.0, 1.0, 1.0, 1.0] {
            buf.extend_from_slice(&v.to_le_bytes());
        }
        push_str(&mut buf, "Default");
        buf.extend_from_slice(b"COLI");
        buf.extend_from_slice(&1i32.to_le_bytes());

        // 0 attachments
        buf.extend_from_slice(&0i32.to_le_bytes());

        // 1 color name
        push_sized_i32(&mut buf, b"ICLN", 1);
        buf.extend_from_slice(&0i32.to_le_bytes());
        push_str(&mut buf, "Default");

        // ADAT (no outer ANIM)
        buf.extend_from_slice(b"ADAT");
        buf.extend_from_slice(&1i32.to_le_bytes());
        let mut name_buf = [0u8; 32];
        name_buf[..4].copy_from_slice(b"Idle");
        buf.extend_from_slice(&name_buf);
        buf.extend_from_slice(&0.1f32.to_le_bytes());
        buf.extend_from_slice(&1i32.to_le_bytes());
        buf.extend_from_slice(&0i32.to_le_bytes());

        // Trailing colors
        if version == MdlVersion::V010 {
            buf.extend_from_slice(&0xFFFFFFFFu32.to_le_bytes()); // diffuse
        }
        if version == MdlVersion::V009 || version == MdlVersion::V010 {
            buf.extend_from_slice(&0x01020304u32.to_le_bytes()); // reflections
            buf.extend_from_slice(&0x05060708u32.to_le_bytes()); // specular
            buf.extend_from_slice(&0x090A0B0Cu32.to_le_bytes()); // bump
        }

        buf
    }

    #[test]
    fn test_mdl_v007_v008_v009_v010() {
        let cases = [
            (MdlVersion::V007, 0, false, true, FrameVertexFormat::Afvx),
            (MdlVersion::V008, 0, false, false, FrameVertexFormat::Afvx),
            (
                MdlVersion::V009,
                MDL_FLAG_16BIT_VERTICES,
                false,
                false,
                FrameVertexFormat::Av16,
            ),
            (
                MdlVersion::V010,
                MDL_FLAG_16BIT_VERTICES,
                true,
                false,
                FrameVertexFormat::Av17,
            ),
        ];

        for (ver, flags, use_av17, use_stmk, expected_fmt) in cases {
            let data = build_synthetic_mdl(ver, flags, use_av17, use_stmk);
            let mdl = MdlFile::parse(&data).unwrap_or_else(|e| panic!("{ver:?} failed: {e}"));
            assert_eq!(mdl.version, ver);
            assert_eq!(mdl.vertex_format, expected_fmt);
            assert!(mdl.collide_as_cube);
            let pos = mdl.frame_positions(0).unwrap();
            assert_eq!(
                pos,
                vec![[1.0, 2.0, 3.0], [6.0, 2.0, 3.0], [1.0, 12.0, 3.0]]
            );
            let obj = mdl.to_obj(0, 0).unwrap();
            assert!(obj.contains("f 1/1 2/2 3/3"));
        }
    }
}
