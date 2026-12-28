use crate::mdl_anim::{encode_animated_v10, AnimatedMdlInput};
use crate::{Error, Result};

/// Parsed Wavefront `.obj` mesh data for static and animated `.mdl` encoding.
#[derive(Debug, Clone, PartialEq)]
pub struct ObjMesh {
    pub positions: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    /// Triangles as 3 `(position_index, uv_index)` pairs.
    pub triangles: Vec<[(usize, usize); 3]>,
    /// Optional `usemtl` surface name for each triangle (1-to-1 with `triangles`).
    pub triangle_materials: Vec<Option<String>>,
}

/// Options controlling static `.mdl` V010 encoding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MdlEncodeOptions {
    pub mex_width: i32,
    pub mex_height: i32,
    pub surface_name: String,
}

impl Default for MdlEncodeOptions {
    fn default() -> Self {
        Self {
            mex_width: 256,
            mex_height: 256,
            surface_name: "Default".to_string(),
        }
    }
}

fn resolve_obj_index(raw: &str, count: usize, line_no: usize, kind: &str) -> Result<usize> {
    let idx: isize = raw
        .parse()
        .map_err(|_| Error::new(line_no, format!("invalid OBJ {kind} index '{raw}'")))?;
    if idx == 0 {
        return Err(Error::new(line_no, format!("OBJ {kind} index cannot be 0")));
    }
    let resolved = if idx > 0 {
        idx - 1
    } else {
        count as isize + idx
    };
    if resolved < 0 || resolved as usize >= count {
        return Err(Error::new(
            line_no,
            format!("OBJ {kind} index {idx} out of range (count {count})"),
        ));
    }
    Ok(resolved as usize)
}

fn parse_vertex_line(rest: &str, line_no: usize) -> Result<[f32; 3]> {
    let mut parts = rest.split_whitespace();
    let x: f32 = parts
        .next()
        .ok_or_else(|| Error::new(line_no, "missing v.x"))?
        .parse()
        .map_err(|_| Error::new(line_no, "invalid v.x float"))?;
    let y: f32 = parts
        .next()
        .ok_or_else(|| Error::new(line_no, "missing v.y"))?
        .parse()
        .map_err(|_| Error::new(line_no, "invalid v.y float"))?;
    let z: f32 = parts
        .next()
        .ok_or_else(|| Error::new(line_no, "missing v.z"))?
        .parse()
        .map_err(|_| Error::new(line_no, "invalid v.z float"))?;
    if !x.is_finite() || !y.is_finite() || !z.is_finite() {
        return Err(Error::new(line_no, "non-finite vertex position in OBJ"));
    }
    Ok([x, y, z])
}

/// Parses only vertex positions (`v x y z`) from a Wavefront `.obj` string, preserving exact order.
pub fn parse_obj_positions(obj_text: &str) -> Result<Vec<[f32; 3]>> {
    let mut positions = Vec::new();
    for (line_idx, raw_line) in obj_text.lines().enumerate() {
        let line_no = line_idx + 1;
        let line = raw_line.trim();
        if let Some(rest) = line.strip_prefix("v ") {
            positions.push(parse_vertex_line(rest, line_no)?);
        } else if let Some(rest) = line.strip_prefix("v\t") {
            positions.push(parse_vertex_line(rest, line_no)?);
        }
    }
    if positions.is_empty() {
        return Err(Error::new(0, "OBJ frame contains no vertices"));
    }
    Ok(positions)
}

/// Parses a Wavefront `.obj` text string into positions, UVs, triangulated faces, and `usemtl` names.
pub fn parse_obj(obj_text: &str) -> Result<ObjMesh> {
    let mut positions: Vec<[f32; 3]> = Vec::new();
    let mut uvs: Vec<[f32; 2]> = Vec::new();
    let mut triangles: Vec<[(usize, usize); 3]> = Vec::new();
    let mut triangle_materials: Vec<Option<String>> = Vec::new();
    let mut current_material: Option<String> = None;
    let mut default_uv: Option<usize> = None;

    for (line_idx, raw_line) in obj_text.lines().enumerate() {
        let line_no = line_idx + 1;
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        // Preserve full material name after `usemtl` (including spaces, `#`, and backslashes).
        if let Some(rest) = trimmed.strip_prefix("usemtl") {
            if rest.is_empty() || rest.starts_with(char::is_whitespace) {
                let name = rest.trim();
                current_material = if name.is_empty() {
                    None
                } else {
                    Some(name.to_string())
                };
                continue;
            }
        }

        let line = trimmed.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(cmd) = parts.next() else {
            continue;
        };
        match cmd {
            "v" => {
                let rest = &line[cmd.len()..];
                positions.push(parse_vertex_line(rest, line_no)?);
            }
            "vt" => {
                let u: f32 = parts
                    .next()
                    .ok_or_else(|| Error::new(line_no, "missing vt.u"))?
                    .parse()
                    .map_err(|_| Error::new(line_no, "invalid vt.u float"))?;
                let v: f32 = parts
                    .next()
                    .map(|s| {
                        s.parse::<f32>()
                            .map_err(|_| Error::new(line_no, "invalid vt.v float"))
                    })
                    .transpose()?
                    .unwrap_or(0.0);
                if !u.is_finite() || !v.is_finite() {
                    return Err(Error::new(line_no, "non-finite UV coordinate in OBJ"));
                }
                uvs.push([u, v]);
            }
            "f" => {
                let mut corners: Vec<(usize, usize)> = Vec::new();
                for token in parts {
                    let mut segs = token.split('/');
                    let v_str = segs.next().ok_or_else(|| {
                        Error::new(line_no, format!("empty face corner '{token}'"))
                    })?;
                    let v_idx = resolve_obj_index(v_str, positions.len(), line_no, "position")?;
                    let vt_idx = match segs.next() {
                        Some(vt_str) if !vt_str.is_empty() => {
                            resolve_obj_index(vt_str, uvs.len(), line_no, "uv")?
                        }
                        _ => *default_uv.get_or_insert_with(|| {
                            let idx = uvs.len();
                            uvs.push([0.0, 0.0]);
                            idx
                        }),
                    };
                    corners.push((v_idx, vt_idx));
                }
                if corners.len() < 3 {
                    return Err(Error::new(
                        line_no,
                        format!("face has fewer than 3 vertices: {}", corners.len()),
                    ));
                }
                // Fan triangulation anchored at vertex 0.
                for i in 2..corners.len() {
                    triangles.push([corners[0], corners[i - 1], corners[i]]);
                    triangle_materials.push(current_material.clone());
                }
            }
            _ => {}
        }
    }

    if positions.is_empty() {
        return Err(Error::new(0, "OBJ mesh contains no vertices"));
    }
    if triangles.is_empty() {
        return Err(Error::new(0, "OBJ mesh contains no faces"));
    }
    if uvs.is_empty() {
        uvs.push([0.0, 0.0]);
    }

    Ok(ObjMesh {
        positions,
        uvs,
        triangles,
        triangle_materials,
    })
}

pub(crate) fn encode_av17_normal(n: [f32; 3]) -> (u8, u8) {
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    let [nx, ny, nz] = if len > 1e-12 {
        [n[0] / len, n[1] / len, n[2] / len]
    } else {
        [0.0, 1.0, 0.0]
    };
    let pitch = ny.clamp(-1.0, 1.0).asin();
    let heading = (-nx).atan2(-nz);
    let h_byte = ((heading.to_degrees() + 180.0) / 360.0 * 255.0)
        .round()
        .clamp(0.0, 255.0) as u8;
    let p_byte = ((pitch.to_degrees() + 90.0) / 180.0 * 255.0)
        .round()
        .clamp(0.0, 255.0) as u8;
    (h_byte, p_byte)
}

pub(crate) fn compute_vertex_normals_from(
    positions: &[[f32; 3]],
    triangles: &[[(usize, usize); 3]],
) -> Vec<[f32; 3]> {
    let mut normals = vec![[0.0f32; 3]; positions.len()];
    for tri in triangles {
        let p0 = positions[tri[0].0];
        let p1 = positions[tri[1].0];
        let p2 = positions[tri[2].0];
        let e1 = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
        let e2 = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
        let cross = [
            e1[1] * e2[2] - e1[2] * e2[1],
            e1[2] * e2[0] - e1[0] * e2[2],
            e1[0] * e2[1] - e1[1] * e2[0],
        ];
        for &(vi, _) in tri {
            normals[vi][0] += cross[0];
            normals[vi][1] += cross[1];
            normals[vi][2] += cross[2];
        }
    }
    normals
}

/// Encodes an [`ObjMesh`] into a single-frame `.mdl` V010 binary stream.
pub fn encode_mesh_v10(mesh: &ObjMesh, opts: &MdlEncodeOptions) -> Result<Vec<u8>> {
    let input = AnimatedMdlInput {
        mex_width: opts.mex_width,
        mex_height: opts.mex_height,
        surface_name: opts.surface_name.clone(),
        frames: vec![mesh.positions.clone()],
        base_mesh: mesh.clone(),
        ..AnimatedMdlInput::default()
    };
    encode_animated_v10(&input)
}

/// Parses a Wavefront `.obj` mesh and encodes it as a single-frame `.mdl` V010 binary stream.
pub fn encode_static_v10(obj_text: &str, opts: &MdlEncodeOptions) -> Result<Vec<u8>> {
    let mesh = parse_obj(obj_text)?;
    encode_mesh_v10(&mesh, opts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mdl::{FrameVertexFormat, MdlFile, MdlVersion};

    #[test]
    fn test_static_v10_round_trip_pyramid_and_quad() {
        let obj = "\
# Simple pyramid with square base (quad) and 4 triangular sides
v -1.0  0.0 -1.0
v  1.0  0.0 -1.0
v  1.0  0.0  1.0
v -1.0  0.0  1.0
v  0.0  2.0  0.0
vt 0.0 0.0
vt 1.0 0.0
vt 1.0 1.0
vt 0.0 1.0
vt 0.5 1.0
f 1/1 2/2 3/3 4/4
f 1/1 5/5 2/2
f 2/2 5/5 3/3
f 3/3 5/5 4/4
f 4/4 5/5 1/1
";
        let opts = MdlEncodeOptions {
            mex_width: 256,
            mex_height: 256,
            surface_name: "Pyramid".to_string(),
        };
        let mesh = parse_obj(obj).unwrap();
        assert_eq!(mesh.positions.len(), 5);
        assert_eq!(mesh.triangles.len(), 6); // 1 quad (2 tris) + 4 tris

        let encoded = encode_static_v10(obj, &opts).unwrap();
        let mdl = MdlFile::parse(&encoded).unwrap();
        assert_eq!(mdl.version, MdlVersion::V010);
        assert_eq!(mdl.vertex_format, FrameVertexFormat::Av17);
        assert_eq!(mdl.frame_count, 1);
        assert_eq!(mdl.vertex_count, 5);
        assert_eq!(mdl.mips.len(), 1);
        assert_eq!(mdl.mips[0].mip_flags, 0x3);
        assert_eq!(mdl.mips[0].polygons.len(), 6);
        assert_eq!(mdl.mips[0].surfaces[0].name, "Pyramid");
        assert_eq!(mdl.mips[0].surfaces[0].on_color_mask, Some(0x4000_0000));
        assert_eq!(mdl.mips[0].surfaces[0].off_color_mask, Some(0x8000_0000));
        assert_eq!(mdl.bytes_consumed, encoded.len());

        let decoded_pos = mdl.frame_positions(0).unwrap();
        for (orig, dec) in mesh.positions.iter().zip(decoded_pos.iter()) {
            for a in 0..3 {
                let tol = 0.5 * mdl.stretch[a] + 1e-5;
                assert!(
                    (orig[a] - dec[a]).abs() <= tol,
                    "axis {a}: orig={} dec={} tol={tol}",
                    orig[a],
                    dec[a]
                );
            }
        }

        let mw = mdl.mex_width as f32;
        let mh = mdl.mex_height as f32;
        for (poly_i, tri) in mesh.triangles.iter().enumerate() {
            let poly = &mdl.mips[0].polygons[poly_i];
            assert_eq!(poly.vertices.len(), 3);
            for (k, &(orig_vi, orig_uvi)) in tri.iter().enumerate() {
                let (dec_mv, dec_tv) = poly.vertices[k];
                assert_eq!(dec_mv as usize, orig_vi);
                let tv = &mdl.mips[0].tex_vertices[dec_tv as usize];
                let dec_u = tv.uv_mex[0] as f32 / mw;
                let dec_v = tv.uv_mex[1] as f32 / mh;
                let orig_uv = mesh.uvs[orig_uvi];
                assert!((orig_uv[0] - dec_u).abs() <= 0.5 / mw + 1e-5);
                assert!((orig_uv[1] - dec_v).abs() <= 0.5 / mh + 1e-5);
            }
        }
    }

    #[test]
    fn test_static_v10_flat_mesh_and_missing_uvs() {
        let obj = "\
v 0.0 0.0 5.0
v 2.0 0.0 5.0
v 0.0 2.0 5.0
f 1 2 3
";
        let opts = MdlEncodeOptions::default();
        let encoded = encode_static_v10(obj, &opts).unwrap();
        let mdl = MdlFile::parse(&encoded).unwrap();
        assert_eq!(mdl.bytes_consumed, encoded.len());
        assert!(mdl.stretch.iter().all(|s| s.is_finite() && *s > 0.0));
        let pos = mdl.frame_positions(0).unwrap();
        for p in &pos {
            assert!((p[2] - 5.0).abs() <= 1e-5);
        }
    }

    #[test]
    fn test_parse_obj_negative_indices_and_usemtl_spaces_and_hashes() {
        let obj = "\
v 0 0 0
v 1 0 0
v 0 1 0
vt 0 0
vt 1 0
vt 0 1
vn 0 0 1
usemtl Material #36
f -3/-3/-1 -2/-2/-1 -1/-1/-1
";
        let mesh = parse_obj(obj).unwrap();
        assert_eq!(mesh.triangles, vec![[(0, 0), (1, 1), (2, 2)]]);
        assert_eq!(
            mesh.triangle_materials,
            vec![Some("Material #36".to_string())]
        );
    }
}
