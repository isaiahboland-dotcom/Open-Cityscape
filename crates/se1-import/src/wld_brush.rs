//! Structured Serious Engine 1 (Build 10000) `.wld` brush/sector/BSP parsing and OBJ export.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;

use crate::wld::{
    read_wld_string, DictScope, EntityInstance, WldFile, ENF_DELETED, RT_BRUSH, RT_FIELDBRUSH,
};
use crate::{format_tag, Plane3d, Reader, Result};

// Sector flags (Section 5.3.1)
pub const BSCF_SELECTED: u32 = 0x0000_0001;
pub const BSCF_HIDDEN: u32 = 0x0000_0002;
pub const BSCF_SELECTEDFORCSG: u32 = 0x0000_0004;
pub const BSCF_OPENSECTOR: u32 = 0x0000_0008;
pub const BSCF_INVISIBLE: u32 = 0x0000_0020;

// Polygon flags (Section 5.4.1)
pub const BPOF_DOUBLESIDED: u32 = 0x0000_0008;
pub const BPOF_SHOOTTHRU: u32 = 0x0000_0010;
pub const BPOF_TRANSPARENT: u32 = 0x0000_0020;
pub const BPOF_PASSABLE: u32 = 0x0000_0800;
pub const BPOF_FULLBRIGHT: u32 = 0x0000_4000;
pub const BPOF_TRANSLUCENT: u32 = 0x0000_8000;
pub const BPOF_INVISIBLE: u32 = 0x0002_0000;
pub const BPOF_PORTAL: u32 = 0x0040_0000;
pub const BPOF_INVALIDTRIANGLES: u32 = 0x2000_0000;
pub const BPOF_OCCLUDER: u32 = 0x4000_0000;

#[derive(Debug, Clone, PartialEq)]
pub struct Brush {
    pub version: i32,
    pub mips: Vec<BrushMip>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BrushMip {
    pub has_brmp: bool,
    pub legacy_mip_factor: Option<f32>,
    pub max_distance: f32,
    pub sectors: Vec<BrushSector>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BrushSector {
    pub has_bsc_tag: bool,
    pub version: i32,
    pub name: String,
    pub color: u32,
    pub ambient: u32,
    pub flags: u32,
    pub flags2: u32,
    pub vis_flags: u32,
    pub vertices: Vec<[f64; 3]>,
    pub planes: Vec<Plane3d>,
    pub edges: Vec<[i32; 2]>,
    pub bpo_version: i32,
    pub polygons: Vec<BrushPolygon>,
    pub has_bsp0: bool,
    pub bsp_nodes: Vec<BspNode>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BrushPolygon {
    pub plane_index: i32,
    pub color: u32,
    pub flags: u32,
    pub textures: [BrushTextureLayer; 3],
    pub properties: BrushPolygonProperties,
    pub poly_edges: Vec<u32>,
    pub tri_verts: Vec<i32>,
    pub tri_elems: Vec<i32>,
    pub shadow_map: ShadowMapMeta,
    pub shadow_color: u32,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct BrushTextureLayer {
    pub texture_file: String,
    pub u_on_s: f32,
    pub u_on_t: f32,
    pub v_on_s: f32,
    pub v_on_t: f32,
    pub u_offset: f32,
    pub v_offset: f32,
    pub scroll: u8,
    pub blend: u8,
    pub tex_flags: u8,
    pub dummy: u8,
    pub tex_color: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BrushPolygonProperties {
    pub surface_type: u8,
    pub illumination_type: u8,
    pub shadow_blend: u8,
    pub mirror_type: u8,
    pub gradient_type: u8,
    pub shadow_cluster_size: i8,
    pub pretender_distance: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShadowMapMeta {
    pub tag: [u8; 4],
    pub flags: u32,
    pub first_mip_level: i32,
    pub mex_offset_x: i32,
    pub mex_offset_y: i32,
    pub mex_width: i32,
    pub mex_height: i32,
    pub layer_chunk: Option<[u8; 4]>,
    pub shal_version: i32,
    pub poly_size_u: i32,
    pub poly_size_v: i32,
    pub layers: Vec<ShadowLayerMeta>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShadowLayerMeta {
    pub flags: u32,
    pub mask_bits_or_bytes: i32,
    pub mask_data: Vec<u8>,
    pub min_u: i32,
    pub min_v: i32,
    pub size_u: i32,
    pub size_v: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BspNode {
    pub split_plane: Plane3d,
    pub location: i32,
    pub front_index: i32,
    pub back_index: i32,
    pub plane_tag: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectorLink {
    pub sector_index: i32,
    pub polygon_indices: Vec<i32>,
}

pub(crate) fn read_texture_layer(
    r: &mut Reader<'_>,
    dict: &DictScope,
) -> Result<BrushTextureLayer> {
    let texture_file = dict.read_filename(r)?;
    let u_on_s = r.read_f32()?;
    let u_on_t = r.read_f32()?;
    let v_on_s = r.read_f32()?;
    let v_on_t = r.read_f32()?;
    let u_offset = r.read_f32()?;
    let v_offset = r.read_f32()?;
    let scroll = r.read_u8()?;
    let blend = r.read_u8()?;
    let tex_flags = r.read_u8()?;
    let dummy = r.read_u8()?;
    let tex_color = r.read_u32()?;
    Ok(BrushTextureLayer {
        texture_file,
        u_on_s,
        u_on_t,
        v_on_s,
        v_on_t,
        u_offset,
        v_offset,
        scroll,
        blend,
        tex_flags,
        dummy,
        tex_color,
    })
}

pub(crate) fn read_polygon_properties(r: &mut Reader<'_>) -> Result<BrushPolygonProperties> {
    Ok(BrushPolygonProperties {
        surface_type: r.read_u8()?,
        illumination_type: r.read_u8()?,
        shadow_blend: r.read_u8()?,
        mirror_type: r.read_u8()?,
        gradient_type: r.read_u8()?,
        shadow_cluster_size: r.read_i8()?,
        pretender_distance: r.read_u16()?,
    })
}

pub(crate) fn read_shadow_map(r: &mut Reader<'_>) -> Result<ShadowMapMeta> {
    let tag_pos = r.pos();
    let tag = r.read_tag()?;
    if tag != *b"LSHM" && tag != *b"CTSM" {
        return Err(r.err_at(
            tag_pos,
            format!(
                "expected shadow map tag 'LSHM' or 'CTSM', got {}",
                format_tag(tag)
            ),
        ));
    }
    let flags = r.read_u32()?;
    let first_mip_level = r.read_i32()?;
    let mex_offset_x = r.read_i32()?;
    let mex_offset_y = r.read_i32()?;
    let mex_width = r.read_i32()?;
    let mex_height = r.read_i32()?;

    let mut layer_chunk = None;
    let mut shal_version = 0;
    let mut poly_size_u = 0;
    let mut poly_size_v = 0;
    let mut layers = Vec::new();

    match r.peek_tag() {
        Some(t) if t == *b"SHAL" => {
            r.expect_tag(*b"SHAL")?;
            layer_chunk = Some(t);
            let ver_pos = r.pos();
            shal_version = r.read_i32()?;
            if shal_version != 1 {
                return Err(r.err_at(ver_pos, format!("unsupported SHAL version: {shal_version}")));
            }
            poly_size_u = r.read_i32()?;
            poly_size_v = r.read_i32()?;
            let lc_pos = r.pos();
            let layer_count = r.read_i32()?;
            if layer_count < 0 {
                return Err(r.err_at(lc_pos, format!("negative SHAL layer count: {layer_count}")));
            }
            layers.reserve(layer_count as usize);
            for _ in 0..layer_count {
                let layer_flags = r.read_u32()?;
                let sp_pos = r.pos();
                let size_in_pixels = r.read_i32()?;
                if size_in_pixels < 0 {
                    return Err(r.err_at(
                        sp_pos,
                        format!("negative SHAL mask size_in_pixels: {size_in_pixels}"),
                    ));
                }
                let mask_data = if size_in_pixels != 0 {
                    let byte_len = (size_in_pixels as usize).div_ceil(8);
                    r.read_bytes(byte_len)?.to_vec()
                } else {
                    Vec::new()
                };
                let min_u = r.read_i32()?;
                let min_v = r.read_i32()?;
                let size_u = r.read_i32()?;
                let size_v = r.read_i32()?;
                layers.push(ShadowLayerMeta {
                    flags: layer_flags,
                    mask_bits_or_bytes: size_in_pixels,
                    mask_data,
                    min_u,
                    min_v,
                    size_u,
                    size_v,
                });
            }
        }
        Some(t) if t == *b"SHLA" => {
            r.expect_tag(*b"SHLA")?;
            layer_chunk = Some(t);
            poly_size_u = r.read_i32()?;
            poly_size_v = r.read_i32()?;
            let lc_pos = r.pos();
            let layer_count = r.read_i32()?;
            if layer_count < 0 {
                return Err(r.err_at(lc_pos, format!("negative SHLA layer count: {layer_count}")));
            }
            layers.reserve(layer_count as usize);
            for _ in 0..layer_count {
                let layer_flags = r.read_u32()?;
                let ms_pos = r.pos();
                let mask_size = r.read_i32()?;
                if mask_size < 0 {
                    return Err(r.err_at(ms_pos, format!("negative SHLA mask_size: {mask_size}")));
                }
                let mask_data = r.read_bytes(mask_size as usize)?.to_vec();
                let min_u = r.read_i32()?;
                let min_v = r.read_i32()?;
                let size_u = r.read_i32()?;
                let size_v = r.read_i32()?;
                layers.push(ShadowLayerMeta {
                    flags: layer_flags,
                    mask_bits_or_bytes: mask_size,
                    mask_data,
                    min_u,
                    min_v,
                    size_u,
                    size_v,
                });
            }
        }
        Some(t) if t == *b"SHLY" => {
            r.expect_tag(*b"SHLY")?;
            layer_chunk = Some(t);
            let lc_pos = r.pos();
            let layer_count = r.read_i32()?;
            if layer_count < 0 {
                return Err(r.err_at(lc_pos, format!("negative SHLY layer count: {layer_count}")));
            }
            layers.reserve(layer_count as usize);
            for _ in 0..layer_count {
                let layer_flags = r.read_u32()?;
                let ms_pos = r.pos();
                let mask_size = r.read_i32()?;
                if mask_size < 0 {
                    return Err(r.err_at(ms_pos, format!("negative SHLY mask_size: {mask_size}")));
                }
                let mask_data = r.read_bytes(mask_size as usize)?.to_vec();
                let (min_u, min_v, size_u, size_v) = if (layer_flags & 0x02) != 0 {
                    (r.read_i32()?, r.read_i32()?, r.read_i32()?, r.read_i32()?)
                } else {
                    (0, 0, 0, 0)
                };
                layers.push(ShadowLayerMeta {
                    flags: layer_flags,
                    mask_bits_or_bytes: mask_size,
                    mask_data,
                    min_u,
                    min_v,
                    size_u,
                    size_v,
                });
            }
        }
        _ => {}
    }

    Ok(ShadowMapMeta {
        tag,
        flags,
        first_mip_level,
        mex_offset_x,
        mex_offset_y,
        mex_width,
        mex_height,
        layer_chunk,
        shal_version,
        poly_size_u,
        poly_size_v,
        layers,
    })
}

pub(crate) fn read_bsp_tree(r: &mut Reader<'_>) -> Result<Vec<BspNode>> {
    r.expect_tag(*b"BSP0")?;
    let ver_pos = r.pos();
    let version = r.read_i32()?;
    if version != 1 {
        return Err(r.err_at(ver_pos, format!("unsupported BSP0 version: {version}")));
    }
    let size_pos = r.pos();
    let byte_size = r.read_i32()?;
    if byte_size < 4 {
        return Err(r.err_at(size_pos, format!("invalid BSP0 byte_size: {byte_size}")));
    }
    let payload_start = r.pos();
    let nc_pos = r.pos();
    let node_count = r.read_i32()?;
    if node_count < 0 {
        return Err(r.err_at(nc_pos, format!("negative BSP0 node_count: {node_count}")));
    }
    let expected_size = 4usize
        .checked_add((node_count as usize).saturating_mul(48))
        .ok_or_else(|| r.err_at(nc_pos, "BSP0 size overflow"))?;
    if byte_size as usize != expected_size {
        return Err(r.err_at(
            size_pos,
            format!(
                "BSP0 byte_size mismatch: header says {byte_size}, expected {expected_size} for {node_count} nodes"
            ),
        ));
    }
    let mut nodes = Vec::with_capacity(node_count as usize);
    for _ in 0..node_count {
        let split_plane = r.read_plane_f64()?;
        let location = r.read_i32()?;
        let front_index = r.read_i32()?;
        let back_index = r.read_i32()?;
        let plane_tag = r.read_u32()?;
        nodes.push(BspNode {
            split_plane,
            location,
            front_index,
            back_index,
            plane_tag,
        });
    }
    let consumed = r.pos() - payload_start;
    if consumed != byte_size as usize {
        return Err(r.err(format!(
            "BSP0 payload consumed {consumed} bytes, expected {byte_size}"
        )));
    }
    r.expect_tag(*b"BSPE")?;
    Ok(nodes)
}

pub(crate) fn read_brush_sector(r: &mut Reader<'_>, dict: &DictScope) -> Result<BrushSector> {
    let (has_bsc_tag, bsc_version) = if r.peek_tag() == Some(*b"BSC ") {
        r.expect_tag(*b"BSC ")?;
        (true, r.read_i32()?)
    } else {
        (false, 0)
    };
    let name = if bsc_version >= 1 {
        read_wld_string(r)?
    } else {
        String::new()
    };
    let color = r.read_u32()?;
    let ambient = r.read_u32()?;
    let flags = r.read_u32()?;
    let flags2 = if bsc_version >= 2 { r.read_u32()? } else { 0 };
    let vis_flags = if bsc_version >= 3 { r.read_u32()? } else { 0 };

    // Vertices
    r.expect_tag(*b"VTXs")?;
    let vc_pos = r.pos();
    let vertex_count = r.read_i32()?;
    if vertex_count < 0 {
        return Err(r.err_at(vc_pos, format!("negative VTXs count: {vertex_count}")));
    }
    let mut vertices = Vec::with_capacity(vertex_count as usize);
    for _ in 0..vertex_count {
        vertices.push(r.read_vec3_f64()?);
    }

    // Planes
    r.expect_tag(*b"PLNs")?;
    let pc_pos = r.pos();
    let plane_count = r.read_i32()?;
    if plane_count < 0 {
        return Err(r.err_at(pc_pos, format!("negative PLNs count: {plane_count}")));
    }
    let mut planes = Vec::with_capacity(plane_count as usize);
    for _ in 0..plane_count {
        planes.push(r.read_plane_f64()?);
    }

    // Edges
    r.expect_tag(*b"EDGs")?;
    let ec_pos = r.pos();
    let edge_count = r.read_i32()?;
    if edge_count < 0 {
        return Err(r.err_at(ec_pos, format!("negative EDGs count: {edge_count}")));
    }
    let mut edges = Vec::with_capacity(edge_count as usize);
    for _ in 0..edge_count {
        edges.push([r.read_i32()?, r.read_i32()?]);
    }

    // Polygons
    r.expect_tag(*b"BPOs")?;
    let bv_pos = r.pos();
    let bpo_version = r.read_i32()?;
    if !(1..=4).contains(&bpo_version) {
        return Err(r.err_at(bv_pos, format!("unsupported BPOs version: {bpo_version}")));
    }
    let poly_count_pos = r.pos();
    let polygon_count = r.read_i32()?;
    if polygon_count < 0 {
        return Err(r.err_at(
            poly_count_pos,
            format!("negative BPOs count: {polygon_count}"),
        ));
    }
    let mut polygons = Vec::with_capacity(polygon_count as usize);
    for _ in 0..polygon_count {
        if bpo_version == 1 {
            let tex0 = dict.read_filename(r)?;
            let tex1 = dict.read_filename(r)?;
            let color = r.read_u32()?;
            let mut pflags = r.read_u32()?;
            if (pflags & 0x0000_0007) != 0 {
                pflags |= BPOF_PORTAL;
            }
            let _rot = r.read_f32()?;
            let off_u = r.read_f32()?;
            let off_v = r.read_f32()?;
            let properties = read_polygon_properties(r)?;
            let pec_pos = r.pos();
            let poly_edge_count = r.read_i32()?;
            if poly_edge_count < 0 {
                return Err(r.err_at(
                    pec_pos,
                    format!("negative poly_edge_count: {poly_edge_count}"),
                ));
            }
            let mut poly_edges = Vec::with_capacity(poly_edge_count as usize);
            for _ in 0..poly_edge_count {
                poly_edges.push(r.read_u32()?);
            }
            let shadow_map = read_shadow_map(r)?;
            let _dummy = r.read_u8()?;
            let textures = [
                BrushTextureLayer {
                    texture_file: tex0,
                    u_offset: off_u,
                    v_offset: off_v,
                    ..Default::default()
                },
                BrushTextureLayer {
                    texture_file: tex1,
                    ..Default::default()
                },
                BrushTextureLayer::default(),
            ];
            polygons.push(BrushPolygon {
                plane_index: 0,
                color,
                flags: pflags,
                textures,
                properties,
                poly_edges,
                tri_verts: Vec::new(),
                tri_elems: Vec::new(),
                shadow_map,
                shadow_color: 0,
            });
        } else {
            let plane_index = r.read_i32()?;
            let color = r.read_u32()?;
            let mut pflags = r.read_u32()?;
            if bpo_version < 3 && (pflags & 0x0000_0007) != 0 {
                pflags |= BPOF_PORTAL;
            }
            let t0 = read_texture_layer(r, dict)?;
            let t1 = read_texture_layer(r, dict)?;
            let t2 = read_texture_layer(r, dict)?;
            let properties = read_polygon_properties(r)?;
            let pec_pos = r.pos();
            let poly_edge_count = r.read_i32()?;
            if poly_edge_count < 0 {
                return Err(r.err_at(
                    pec_pos,
                    format!("negative poly_edge_count: {poly_edge_count}"),
                ));
            }
            let mut poly_edges = Vec::with_capacity(poly_edge_count as usize);
            for _ in 0..poly_edge_count {
                poly_edges.push(r.read_u32()?);
            }
            let (tri_verts, tri_elems) = if bpo_version >= 4 {
                let tvc_pos = r.pos();
                let tri_vert_count = r.read_i32()?;
                if tri_vert_count < 0 {
                    return Err(r.err_at(
                        tvc_pos,
                        format!("negative tri_vert_count: {tri_vert_count}"),
                    ));
                }
                let mut tv = Vec::with_capacity(tri_vert_count as usize);
                for _ in 0..tri_vert_count {
                    tv.push(r.read_i32()?);
                }
                let tec_pos = r.pos();
                let tri_elem_count = r.read_i32()?;
                if tri_elem_count < 0 {
                    return Err(r.err_at(
                        tec_pos,
                        format!("negative tri_elem_count: {tri_elem_count}"),
                    ));
                }
                let mut te = Vec::with_capacity(tri_elem_count as usize);
                for _ in 0..tri_elem_count {
                    te.push(r.read_i32()?);
                }
                (tv, te)
            } else {
                (Vec::new(), Vec::new())
            };
            let shadow_map = read_shadow_map(r)?;
            let shadow_color = r.read_u32()?;
            polygons.push(BrushPolygon {
                plane_index,
                color,
                flags: pflags,
                textures: [t0, t1, t2],
                properties,
                poly_edges,
                tri_verts,
                tri_elems,
                shadow_map,
                shadow_color,
            });
        }
    }

    let (has_bsp0, bsp_nodes) = if r.peek_tag() == Some(*b"BSP0") {
        (true, read_bsp_tree(r)?)
    } else {
        (false, Vec::new())
    };

    Ok(BrushSector {
        has_bsc_tag,
        version: bsc_version,
        name,
        color,
        ambient,
        flags,
        flags2,
        vis_flags,
        vertices,
        planes,
        edges,
        bpo_version,
        polygons,
        has_bsp0,
        bsp_nodes,
    })
}

pub(crate) fn read_brush(r: &mut Reader<'_>, dict: &DictScope) -> Result<Brush> {
    r.expect_tag(*b"BR3D")?;
    let ver_pos = r.pos();
    let version = r.read_i32()?;
    if version != 13 && version != 14 {
        return Err(r.err_at(ver_pos, format!("unsupported BR3D version: {version}")));
    }
    let mc_pos = r.pos();
    let mip_count = r.read_i32()?;
    if mip_count < 0 {
        return Err(r.err_at(mc_pos, format!("negative BR3D mip_count: {mip_count}")));
    }
    let mut mips = Vec::with_capacity(mip_count as usize);
    for _ in 0..mip_count {
        let (has_brmp, legacy_mip_factor, max_distance) = if version == 14 {
            if r.peek_tag() == Some(*b"BRMP") {
                r.expect_tag(*b"BRMP")?;
                (true, None, r.read_f32()?)
            } else {
                let factor = r.read_f32()?;
                let dist = if factor == 100.0 {
                    1.0e6
                } else {
                    let f = 640.0 / (2.0 * (45.0_f32.to_radians()).tan());
                    f * 2.0_f32.powf(factor) / 1024.0
                };
                (false, Some(factor), dist)
            }
        } else {
            (false, None, 1.0e6)
        };
        let sc_pos = r.pos();
        let sector_count = r.read_i32()?;
        if sector_count < 0 {
            return Err(r.err_at(
                sc_pos,
                format!("negative BRMP sector_count: {sector_count}"),
            ));
        }
        let mut sectors = Vec::with_capacity(sector_count as usize);
        for _ in 0..sector_count {
            sectors.push(read_brush_sector(r, dict)?);
        }
        mips.push(BrushMip {
            has_brmp,
            legacy_mip_factor,
            max_distance,
            sectors,
        });
    }
    r.expect_tag(*b"BREN")?;
    Ok(Brush { version, mips })
}

pub(crate) fn read_portal_sector_links(r: &mut Reader<'_>) -> Result<Vec<SectorLink>> {
    r.expect_tag(*b"PSLS")?;
    let ver_pos = r.pos();
    let version = r.read_i32()?;
    if version != 1 {
        return Err(r.err_at(ver_pos, format!("unsupported PSLS version: {version}")));
    }
    let size_pos = r.pos();
    let chunk_size = r.read_i32()?;
    if chunk_size < 0 {
        return Err(r.err_at(size_pos, format!("negative PSLS chunk_size: {chunk_size}")));
    }
    let start = r.pos();
    let mut links = Vec::new();
    loop {
        let sector_idx = r.read_i32()?;
        if sector_idx == -1 {
            break;
        }
        let lc_pos = r.pos();
        let link_count = r.read_i32()?;
        if link_count < 0 {
            return Err(r.err_at(lc_pos, format!("negative PSLS link_count: {link_count}")));
        }
        let mut polygon_indices = Vec::with_capacity(link_count as usize);
        for _ in 0..link_count {
            polygon_indices.push(r.read_i32()?);
        }
        links.push(SectorLink {
            sector_index: sector_idx,
            polygon_indices,
        });
    }
    let consumed = r.pos() - start;
    if consumed != chunk_size as usize {
        return Err(r.err_at(
            size_pos,
            format!("PSLS consumed {consumed} bytes, header chunk_size is {chunk_size}"),
        ));
    }
    r.expect_tag(*b"PSLE")?;
    Ok(links)
}

/// Transforms a brush-relative vertex into world space using the owning entity's rotation and position.
pub fn transform_point(v_rel: &[f64; 3], m: [f32; 9], pos: [f32; 3]) -> [f64; 3] {
    let x = v_rel[0];
    let y = v_rel[1];
    let z = v_rel[2];
    [
        (m[0] as f64) * x + (m[1] as f64) * y + (m[2] as f64) * z + (pos[0] as f64),
        (m[3] as f64) * x + (m[4] as f64) * y + (m[5] as f64) * z + (pos[1] as f64),
        (m[6] as f64) * x + (m[7] as f64) * y + (m[8] as f64) * z + (pos[2] as f64),
    ]
}

/// Rotates a direction/normal vector by a row-major 3x3 rotation matrix and normalizes it.
pub fn rotate_normal(n_rel: &[f64; 3], m: [f32; 9]) -> [f32; 3] {
    let x = (m[0] as f64) * n_rel[0] + (m[1] as f64) * n_rel[1] + (m[2] as f64) * n_rel[2];
    let y = (m[3] as f64) * n_rel[0] + (m[4] as f64) * n_rel[1] + (m[5] as f64) * n_rel[2];
    let z = (m[6] as f64) * n_rel[0] + (m[7] as f64) * n_rel[1] + (m[8] as f64) * n_rel[2];
    let len = (x * x + y * y + z * z).sqrt();
    if len > 1e-12 && len.is_finite() {
        [(x / len) as f32, (y / len) as f32, (z / len) as f32]
    } else {
        [0.0, 1.0, 0.0]
    }
}

fn cross_f64(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot_f64(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn normalize_f64(v: [f64; 3]) -> [f64; 3] {
    let len = dot_f64(v, v).sqrt();
    if len > 1e-12 && len.is_finite() {
        [v[0] / len, v[1] / len, v[2] / len]
    } else {
        [1.0, 0.0, 0.0]
    }
}

/// Computes normalized brush polygon UV coordinates `(u, v)` from a brush-relative vertex,
/// plane `(normal, distance)`, and texture mapping layer (`WLD-FORMAT.md` §8.3).
pub fn compute_polygon_uv(v_rel: &[f64; 3], plane: &Plane3d, tex: &BrushTextureLayer) -> [f32; 2] {
    let n = plane.normal;
    let d = plane.distance;
    let v_o = [n[0] * d, n[1] * d, n[2] * d];
    let axis = if n[1].abs() > 0.5 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let v_u = normalize_f64(cross_f64(axis, n));
    let v_v = cross_f64(v_u, n);
    let diff = [v_rel[0] - v_o[0], v_rel[1] - v_o[1], v_rel[2] - v_o[2]];
    let s = dot_f64(v_u, diff);
    let t = dot_f64(v_v, diff);
    let u = s * (tex.u_on_s as f64) + t * (tex.u_on_t as f64) + (tex.u_offset as f64);
    let v = s * (tex.v_on_s as f64) + t * (tex.v_on_t as f64) + (tex.v_offset as f64);
    [
        if u.is_finite() { u as f32 } else { 0.0 },
        if v.is_finite() { v as f32 } else { 0.0 },
    ]
}

/// Returns triangulated vertex index triples into `sec.vertices`.
pub fn triangulate_polygon(sec: &BrushSector, poly: &BrushPolygon) -> Vec<[usize; 3]> {
    let mut tris = Vec::new();
    if (poly.flags & BPOF_INVALIDTRIANGLES) == 0
        && poly.tri_elems.len() >= 3
        && poly.tri_elems.len().is_multiple_of(3)
    {
        for chunk in poly.tri_elems.as_chunks::<3>().0 {
            let (i0, i1, i2) = (chunk[0], chunk[1], chunk[2]);
            if i0 < 0 || i1 < 0 || i2 < 0 {
                continue;
            }
            let (Some(&v0), Some(&v1), Some(&v2)) = (
                poly.tri_verts.get(i0 as usize),
                poly.tri_verts.get(i1 as usize),
                poly.tri_verts.get(i2 as usize),
            ) else {
                continue;
            };
            if v0 >= 0 && v1 >= 0 && v2 >= 0 {
                tris.push([v0 as usize, v1 as usize, v2 as usize]);
            }
        }
        if !tris.is_empty() {
            return tris;
        }
    }

    // Fallback: ordered edge loop fan triangulation
    let mut loop_verts = Vec::new();
    for &raw_edge in &poly.poly_edges {
        let edge_idx = (raw_edge & 0x7FFF_FFFF) as usize;
        let reverse = (raw_edge & 0x8000_0000) != 0;
        let Some(edge) = sec.edges.get(edge_idx) else {
            continue;
        };
        let v_start = if reverse { edge[1] } else { edge[0] };
        let v_end = if reverse { edge[0] } else { edge[1] };
        if v_start < 0 || v_end < 0 {
            continue;
        }
        if let (Some(&first), Some(&last)) = (loop_verts.first(), loop_verts.last()) {
            if first == v_start as usize && loop_verts.len() >= 3 {
                break;
            } else if last != v_start as usize {
                loop_verts.push(v_start as usize);
            }
        } else {
            loop_verts.push(v_start as usize);
        }
        loop_verts.push(v_end as usize);
    }
    if loop_verts.len() >= 2 && loop_verts.first() == loop_verts.last() {
        loop_verts.pop();
    }
    if loop_verts.len() >= 3 {
        let v0 = loop_verts[0];
        for i in 1..(loop_verts.len() - 1) {
            tris.push([v0, loop_verts[i], loop_verts[i + 1]]);
        }
    }
    tris
}

fn sanitize_ident(raw: &str, fallback: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '.' || ch == '-' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() {
        fallback.to_string()
    } else {
        out
    }
}

/// Maps each brush index to its owning non-deleted `RT_BRUSH`/`RT_FIELDBRUSH` entity.
pub fn brush_owners(wld: &WldFile) -> BTreeMap<usize, &EntityInstance> {
    let mut owner_by_brush: BTreeMap<usize, &EntityInstance> = BTreeMap::new();
    for ent in &wld.entities {
        if (ent.render_type == RT_BRUSH || ent.render_type == RT_FIELDBRUSH)
            && (ent.flags & ENF_DELETED) == 0
        {
            if let Some(bi) = ent.brush_index {
                if bi >= 0 {
                    owner_by_brush.entry(bi as usize).or_insert(ent);
                }
            }
        }
    }
    owner_by_brush
}

/// Exports `.wld` brush geometry (mip 0 per brush) as a Wavefront OBJ string in world space,
/// including vertex normals (`vn`), texture coordinates (`vt`), and `usemtl` material groups.
pub fn export_wld_to_obj(wld: &WldFile) -> String {
    let owners = brush_owners(wld);
    let mut out = String::new();
    let _ = writeln!(out, "# Exported by se1-import wld::to_obj");
    let _ = writeln!(out, "# World: {}", wld.world_info.world_name);

    let mut next_v: usize = 1;
    let mut next_vt: usize = 1;
    let mut next_vn: usize = 1;
    let mut current_mtl = String::new();

    for (bi, brush) in wld.brushes.iter().enumerate() {
        let Some(mip) = brush.mips.first() else {
            continue;
        };
        let (pos, rot, owner_label) = if let Some(ent) = owners.get(&bi) {
            (
                ent.placement.position,
                ent.rotation,
                format!("brush_{bi}_entity_{}", ent.entity_id),
            )
        } else {
            (
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
                format!("brush_{bi}"),
            )
        };

        let mut obj_header_written = false;
        for (si, sec) in mip.sectors.iter().enumerate() {
            if (sec.flags & BSCF_INVISIBLE) != 0 {
                continue;
            }
            let mut valid_polys: Vec<(&BrushPolygon, Vec<[usize; 3]>)> = Vec::new();
            for poly in &sec.polygons {
                if (poly.flags & (BPOF_INVISIBLE | BPOF_PORTAL)) != 0 {
                    continue;
                }
                let tris: Vec<[usize; 3]> = triangulate_polygon(sec, poly)
                    .into_iter()
                    .filter(|&[a, b, c]| {
                        a < sec.vertices.len()
                            && b < sec.vertices.len()
                            && c < sec.vertices.len()
                            && a != b
                            && b != c
                            && a != c
                    })
                    .collect();
                if !tris.is_empty() {
                    valid_polys.push((poly, tris));
                }
            }
            if valid_polys.is_empty() {
                continue;
            }

            if !obj_header_written {
                let _ = writeln!(out, "o {owner_label}");
                obj_header_written = true;
            }
            let group_fallback = format!("sector_{si}");
            let group_name = if sec.name.is_empty() {
                group_fallback
            } else {
                sanitize_ident(&sec.name, &group_fallback)
            };
            let _ = writeln!(out, "g {group_name}");

            let base_v = next_v;
            for v in &sec.vertices {
                let w = transform_point(v, rot, pos);
                let _ = writeln!(out, "v {:.6} {:.6} {:.6}", w[0], w[1], w[2]);
                next_v += 1;
            }

            for (poly, tris) in valid_polys {
                let plane_opt = if poly.plane_index >= 0 {
                    sec.planes.get(poly.plane_index as usize)
                } else {
                    None
                };
                let wn = if let Some(pl) = plane_opt {
                    rotate_normal(&pl.normal, rot)
                } else {
                    let [a, b, c] = tris[0];
                    let va = sec.vertices[a];
                    let vb = sec.vertices[b];
                    let vc = sec.vertices[c];
                    let e1 = [vb[0] - va[0], vb[1] - va[1], vb[2] - va[2]];
                    let e2 = [vc[0] - va[0], vc[1] - va[1], vc[2] - va[2]];
                    rotate_normal(&cross_f64(e1, e2), rot)
                };
                let vn_idx = next_vn;
                let _ = writeln!(out, "vn {:.6} {:.6} {:.6}", wn[0], wn[1], wn[2]);
                next_vn += 1;

                let mut vt_map: HashMap<usize, usize> = HashMap::new();
                for &[a, b, c] in &tris {
                    for vi in [a, b, c] {
                        vt_map.entry(vi).or_insert_with(|| {
                            let uv = if let Some(pl) = plane_opt {
                                compute_polygon_uv(&sec.vertices[vi], pl, &poly.textures[0])
                            } else {
                                [0.0, 0.0]
                            };
                            // Negate V for Blender bottom-up UV convention.
                            let v_coord = if uv[1].is_finite() { -uv[1] } else { 0.0 };
                            let u_coord = if uv[0].is_finite() { uv[0] } else { 0.0 };
                            let idx = next_vt;
                            let _ = writeln!(out, "vt {:.6} {:.6}", u_coord, v_coord);
                            next_vt += 1;
                            idx
                        });
                    }
                }

                let mat_fallback = format!("surface_{}", poly.properties.surface_type);
                let mat_name = if poly.textures[0].texture_file.is_empty() {
                    mat_fallback
                } else {
                    sanitize_ident(&poly.textures[0].texture_file, &mat_fallback)
                };
                if mat_name != current_mtl {
                    let _ = writeln!(out, "usemtl {mat_name}");
                    current_mtl = mat_name;
                }

                for [a, b, c] in tris {
                    let (vta, vtb, vtc) = (vt_map[&a], vt_map[&b], vt_map[&c]);
                    let _ = writeln!(
                        out,
                        "f {}/{}/{} {}/{}/{} {}/{}/{}",
                        base_v + a,
                        vta,
                        vn_idx,
                        base_v + b,
                        vtb,
                        vn_idx,
                        base_v + c,
                        vtc,
                        vn_idx
                    );
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wld::{BackdropParams, WorldInfo};
    use crate::Placement3D;

    #[test]
    fn compute_polygon_uv_projects_with_scale_and_offset() {
        let plane = Plane3d {
            normal: [0.0, 0.0, 1.0],
            distance: 0.0,
        };
        let layer = BrushTextureLayer {
            u_on_s: 0.5,
            u_on_t: 0.0,
            v_on_s: 0.0,
            v_on_t: 0.25,
            u_offset: 1.0,
            v_offset: 2.0,
            ..Default::default()
        };
        let uv0 = compute_polygon_uv(&[0.0, 0.0, 0.0], &plane, &layer);
        assert!((uv0[0] - 1.0).abs() < 1e-6);
        assert!((uv0[1] - 2.0).abs() < 1e-6);

        let uv1 = compute_polygon_uv(&[2.0, 4.0, 0.0], &plane, &layer);
        // axis = (0,1,0), v_u = norm(cross((0,1,0),(0,0,1))) = (1,0,0), v_v = cross((1,0,0),(0,0,1)) = (0,-1,0)
        assert!((uv1[0] - 2.0).abs() < 1e-6);
        assert!((uv1[1] - 1.0).abs() < 1e-6);
    }

    #[test]
    fn export_wld_to_obj_emits_uvs_normals_and_usemtl() {
        let sec = BrushSector {
            has_bsc_tag: true,
            version: 3,
            name: "Main Room".into(),
            color: 0xFFFFFFFF,
            ambient: 0x808080FF,
            flags: 0,
            flags2: 0,
            vis_flags: 0,
            vertices: vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]],
            planes: vec![Plane3d {
                normal: [0.0, 0.0, 1.0],
                distance: 0.0,
            }],
            edges: vec![[0, 1], [1, 2], [2, 0]],
            bpo_version: 4,
            polygons: vec![BrushPolygon {
                plane_index: 0,
                color: 0xFFFFFFFF,
                flags: 0,
                textures: [
                    BrushTextureLayer {
                        texture_file: "Textures\\Brick.tex".into(),
                        u_on_s: 0.5,
                        v_on_t: 0.5,
                        ..Default::default()
                    },
                    BrushTextureLayer::default(),
                    BrushTextureLayer::default(),
                ],
                properties: BrushPolygonProperties::default(),
                poly_edges: vec![0, 1, 2],
                tri_verts: vec![0, 1, 2],
                tri_elems: vec![0, 1, 2],
                shadow_map: ShadowMapMeta {
                    tag: *b"LSHM",
                    flags: 0,
                    first_mip_level: 0,
                    mex_offset_x: 0,
                    mex_offset_y: 0,
                    mex_width: 0,
                    mex_height: 0,
                    layer_chunk: None,
                    shal_version: 0,
                    poly_size_u: 0,
                    poly_size_v: 0,
                    layers: Vec::new(),
                },
                shadow_color: 0xFFFFFFFF,
            }],
            has_bsp0: false,
            bsp_nodes: Vec::new(),
        };
        let wld = WldFile {
            build_major: Some(10000),
            brush_world_info: None,
            has_brush_dict: true,
            brush_dict_entries: vec!["Textures\\Brick.tex".into()],
            brushes: vec![Brush {
                version: 14,
                mips: vec![BrushMip {
                    has_brmp: true,
                    legacy_mip_factor: None,
                    max_distance: 1000.0,
                    sectors: vec![sec],
                }],
            }],
            has_psls: false,
            portal_sector_links: Vec::new(),
            has_trar: false,
            terrain_count: 0,
            has_state_dict: false,
            state_dict_entries: Vec::new(),
            state_version: 9,
            world_info: WorldInfo {
                has_dtrs: false,
                world_name: "Test".into(),
                spawn_flags: 0,
                description: String::new(),
                has_ssm3: false,
                missions: Vec::new(),
            },
            background_color: 0,
            has_nfid: false,
            next_entity_id: 1,
            bg_viewer_id: -1,
            backdrop: BackdropParams {
                up_file: String::new(),
                front_file: String::new(),
                right_file: String::new(),
                params: [0.0; 12],
            },
            backdrop_object: String::new(),
            view_focus: Placement3D {
                position: [0.0; 3],
                angles: [0.0; 3],
            },
            view_target_dist: 10.0,
            thumb_focus: None,
            entity_by_id: true,
            entities: vec![EntityInstance {
                entity_id: 7,
                class_file: "Classes\\WorldBase.ecl".into(),
                placement: Placement3D {
                    position: [10.0, 20.0, 30.0],
                    angles: [0.0; 3],
                },
                render_type: RT_BRUSH,
                physics_flags: 0,
                collision_flags: 0,
                spawn_flags: 0,
                flags: 0,
                rotation: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
                brush_index: Some(0),
                terrain_index: None,
                model: None,
                parent: None,
                properties: Vec::new(),
                has_ligh: false,
                light_layers: Vec::new(),
                trailer: crate::wld::EntityTrailer::Empty,
                trailer_bytes: Vec::new(),
                trailer_bytes_skipped: 0,
            }],
            has_enor: false,
            entity_order: Vec::new(),
            has_esl2: false,
            entity_sector_links: Vec::new(),
        };

        let obj = export_wld_to_obj(&wld);
        assert!(obj.contains("o brush_0_entity_7"));
        assert!(obj.contains("g Main_Room"));
        assert!(obj.contains("v 10.000000 20.000000 30.000000"));
        assert!(obj.contains("vn 0.000000 0.000000 1.000000"));
        assert!(obj.contains("vt "));
        assert!(obj.contains("usemtl Textures_Brick.tex"));
        assert!(obj.contains("f 1/1/1 2/2/1 3/3/1"));
    }

    #[test]
    fn triangulate_polygon_handles_bad_and_degenerate_edges() {
        let sec = BrushSector {
            has_bsc_tag: false,
            version: 0,
            name: String::new(),
            color: 0,
            ambient: 0,
            flags: 0,
            flags2: 0,
            vis_flags: 0,
            vertices: vec![[0.0; 3], [1.0, 0.0, 0.0]],
            planes: Vec::new(),
            edges: vec![[0, 1], [-1, 0], [0, -1]],
            bpo_version: 4,
            polygons: Vec::new(),
            has_bsp0: false,
            bsp_nodes: Vec::new(),
        };
        let poly = BrushPolygon {
            plane_index: 0,
            color: 0,
            flags: 0,
            textures: [
                BrushTextureLayer::default(),
                BrushTextureLayer::default(),
                BrushTextureLayer::default(),
            ],
            properties: BrushPolygonProperties::default(),
            poly_edges: vec![0, 1, 2, 99],
            tri_verts: vec![0, -1, 1],
            tri_elems: vec![0, 1, 2],
            shadow_map: ShadowMapMeta {
                tag: *b"LSHM",
                flags: 0,
                first_mip_level: 0,
                mex_offset_x: 0,
                mex_offset_y: 0,
                mex_width: 0,
                mex_height: 0,
                layer_chunk: None,
                shal_version: 0,
                poly_size_u: 0,
                poly_size_v: 0,
                layers: Vec::new(),
            },
            shadow_color: 0,
        };
        assert!(triangulate_polygon(&sec, &poly).is_empty());
    }
}
