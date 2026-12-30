//! Minimal vector/matrix/frustum math (Y-up, right-handed, column-major `Mat4`).

pub type Vec3 = [f32; 3];
/// Column-major 4x4 matrix: element `(row, col)` lives at `m[col * 4 + row]`.
pub type Mat4 = [f32; 16];

pub fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn scale(a: Vec3, s: f32) -> Vec3 {
    [a[0] * s, a[1] * s, a[2] * s]
}

pub fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn length(a: Vec3) -> f32 {
    dot(a, a).sqrt()
}

pub fn normalize(a: Vec3) -> Vec3 {
    let len = length(a);
    if len > 1e-9 && len.is_finite() {
        scale(a, 1.0 / len)
    } else {
        [0.0, 0.0, 0.0]
    }
}

pub const IDENTITY: Mat4 = [
    1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
];

/// Returns `a * b` (apply `b` first, then `a`).
pub fn mat4_mul(a: &Mat4, b: &Mat4) -> Mat4 {
    let mut out = [0.0f32; 16];
    for c in 0..4 {
        for r in 0..4 {
            let mut s = 0.0;
            for k in 0..4 {
                s += a[k * 4 + r] * b[c * 4 + k];
            }
            out[c * 4 + r] = s;
        }
    }
    out
}

/// OpenGL-style perspective projection (clip-space depth in `[-1, 1]`).
pub fn perspective(fovy_rad: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
    let f = 1.0 / (fovy_rad * 0.5).tan();
    let mut m = [0.0f32; 16];
    m[0] = f / aspect.max(1e-4);
    m[5] = f;
    m[10] = (far + near) / (near - far);
    m[11] = -1.0;
    m[14] = 2.0 * far * near / (near - far);
    m
}

/// View matrix for an eye looking along `forward` with the given `up` hint.
pub fn look_to(eye: Vec3, forward: Vec3, up: Vec3) -> Mat4 {
    let f = normalize(forward);
    let s = normalize(cross(f, up));
    let u = cross(s, f);
    [
        s[0],
        u[0],
        -f[0],
        0.0,
        s[1],
        u[1],
        -f[1],
        0.0,
        s[2],
        u[2],
        -f[2],
        0.0,
        -dot(s, eye),
        -dot(u, eye),
        dot(f, eye),
        1.0,
    ]
}

/// Builds a model matrix from a row-major 3x3 rotation (`FLOATmatrix3D`), a per-axis stretch
/// applied in model space, and a translation.
pub fn model_matrix(rot: [f32; 9], stretch: Vec3, pos: Vec3) -> Mat4 {
    [
        rot[0] * stretch[0],
        rot[3] * stretch[0],
        rot[6] * stretch[0],
        0.0,
        rot[1] * stretch[1],
        rot[4] * stretch[1],
        rot[7] * stretch[1],
        0.0,
        rot[2] * stretch[2],
        rot[5] * stretch[2],
        rot[8] * stretch[2],
        0.0,
        pos[0],
        pos[1],
        pos[2],
        1.0,
    ]
}

pub fn transform_point(m: &Mat4, p: Vec3) -> Vec3 {
    [
        m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12],
        m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13],
        m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14],
    ]
}

/// Forward direction for heading/pitch in degrees. Heading `0` looks down `-Z`; positive heading
/// turns counter-clockwise when viewed from above (matches `ANGLE3D` rotation of `(0, 0, -1)`).
pub fn forward_from_angles(heading_deg: f32, pitch_deg: f32) -> Vec3 {
    let (sh, ch) = heading_deg.to_radians().sin_cos();
    let (sp, cp) = pitch_deg.to_radians().sin_cos();
    [-sh * cp, sp, -ch * cp]
}

/// Six normalized view-frustum planes `(nx, ny, nz, d)` with inward-facing normals.
#[derive(Debug, Clone, Copy)]
pub struct Frustum {
    pub planes: [[f32; 4]; 6],
}

impl Frustum {
    /// Extracts planes from a combined `projection * view` matrix (Gribb/Hartmann).
    pub fn from_view_proj(m: &Mat4) -> Self {
        let row = |i: usize| [m[i], m[4 + i], m[8 + i], m[12 + i]];
        let (r0, r1, r2, r3) = (row(0), row(1), row(2), row(3));
        let comb = |a: [f32; 4], b: [f32; 4], sign: f32| {
            let mut p = [0.0f32; 4];
            for i in 0..4 {
                p[i] = a[i] + sign * b[i];
            }
            let len = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt().max(1e-12);
            [p[0] / len, p[1] / len, p[2] / len, p[3] / len]
        };
        Self {
            planes: [
                comb(r3, r0, 1.0),
                comb(r3, r0, -1.0),
                comb(r3, r1, 1.0),
                comb(r3, r1, -1.0),
                comb(r3, r2, 1.0),
                comb(r3, r2, -1.0),
            ],
        }
    }

    pub fn sphere_visible(&self, center: Vec3, radius: f32) -> bool {
        self.planes
            .iter()
            .all(|p| p[0] * center[0] + p[1] * center[1] + p[2] * center[2] + p[3] >= -radius)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(m: &Mat4, p: Vec3) -> [f32; 3] {
        let x = m[0] * p[0] + m[4] * p[1] + m[8] * p[2] + m[12];
        let y = m[1] * p[0] + m[5] * p[1] + m[9] * p[2] + m[13];
        let z = m[2] * p[0] + m[6] * p[1] + m[10] * p[2] + m[14];
        let w = m[3] * p[0] + m[7] * p[1] + m[11] * p[2] + m[15];
        [x / w, y / w, z / w]
    }

    #[test]
    fn identity_multiplication_is_neutral() {
        let m = look_to([1.0, 2.0, 3.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]);
        assert_eq!(mat4_mul(&IDENTITY, &m), m);
        assert_eq!(mat4_mul(&m, &IDENTITY), m);
    }

    #[test]
    fn view_proj_maps_point_ahead_into_ndc() {
        let view = look_to([0.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]);
        let proj = perspective(90f32.to_radians(), 1.0, 0.1, 100.0);
        let vp = mat4_mul(&proj, &view);
        let ndc = project(&vp, [0.0, 0.0, -10.0]);
        assert!(ndc[0].abs() < 1e-5 && ndc[1].abs() < 1e-5);
        assert!(ndc[2] > -1.0 && ndc[2] < 1.0);
        // 45 degrees up-right at 90 degree FOV lands on the NDC corner.
        let corner = project(&vp, [10.0, 10.0, -10.0]);
        assert!((corner[0] - 1.0).abs() < 1e-4 && (corner[1] - 1.0).abs() < 1e-4);
    }

    #[test]
    fn frustum_classifies_spheres() {
        let view = look_to([0.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]);
        let proj = perspective(60f32.to_radians(), 16.0 / 9.0, 0.1, 200.0);
        let fr = Frustum::from_view_proj(&mat4_mul(&proj, &view));
        assert!(fr.sphere_visible([0.0, 0.0, -20.0], 1.0));
        assert!(!fr.sphere_visible([0.0, 0.0, 20.0], 1.0));
        assert!(!fr.sphere_visible([0.0, 0.0, -500.0], 1.0));
        assert!(!fr.sphere_visible([500.0, 0.0, -20.0], 1.0));
        // A huge sphere behind the camera that still reaches the frustum stays visible.
        assert!(fr.sphere_visible([0.0, 0.0, 5.0], 30.0));
    }

    #[test]
    fn forward_matches_wld_angle_matrix() {
        for &(h, p) in &[(0.0f32, 0.0f32), (90.0, 0.0), (33.0, 20.0), (-140.0, -35.0)] {
            let m = se1_import::wld::angles_to_rotation_matrix([h, p, 0.0]);
            let expected = [-m[2], -m[5], -m[8]];
            let f = forward_from_angles(h, p);
            for i in 0..3 {
                assert!((f[i] - expected[i]).abs() < 1e-5, "h={h} p={p} axis {i}");
            }
        }
    }

    #[test]
    fn model_matrix_applies_rotation_stretch_and_translation() {
        let rot = se1_import::wld::angles_to_rotation_matrix([90.0, 0.0, 0.0]);
        let m = model_matrix(rot, [2.0, 1.0, 1.0], [10.0, 0.0, 0.0]);
        let p = transform_point(&m, [1.0, 0.0, 0.0]);
        // Stretch (2) then heading 90: local +X maps to world -Z.
        assert!((p[0] - 10.0).abs() < 1e-5);
        assert!((p[2] - 2.0).abs() < 1e-4 || (p[2] + 2.0).abs() < 1e-4);
    }
}
