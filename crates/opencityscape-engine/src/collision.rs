//! Static triangle-soup collision world with a uniform XZ grid, plus sphere push-out queries.

use std::collections::HashMap;

use crate::math::{add, cross, dot, length, normalize, scale, sub, Vec3};

const CELL_SIZE: f32 = 8.0;
/// Triangles spanning more cells than this are kept in a global list instead of the grid.
const MAX_CELLS_PER_TRI: i64 = 1024;

#[derive(Debug, Clone, Copy)]
pub struct Tri {
    pub a: Vec3,
    pub b: Vec3,
    pub c: Vec3,
    pub min: Vec3,
    pub max: Vec3,
}

#[derive(Debug, Default)]
pub struct CollisionWorld {
    tris: Vec<Tri>,
    grid: HashMap<(i32, i32), Vec<u32>>,
    global: Vec<u32>,
}

fn cell_of(v: f32) -> i32 {
    (v / CELL_SIZE).floor() as i32
}

impl CollisionWorld {
    /// Builds the grid from world-space triangles, discarding degenerate/non-finite ones.
    pub fn new(triangles: impl IntoIterator<Item = [Vec3; 3]>) -> Self {
        let mut world = Self::default();
        for [a, b, c] in triangles {
            if ![a, b, c].iter().all(|p| p.iter().all(|v| v.is_finite())) {
                continue;
            }
            if length(cross(sub(b, a), sub(c, a))) < 1e-8 {
                continue;
            }
            let mut min = a;
            let mut max = a;
            for p in [b, c] {
                for i in 0..3 {
                    min[i] = min[i].min(p[i]);
                    max[i] = max[i].max(p[i]);
                }
            }
            let id = world.tris.len() as u32;
            world.tris.push(Tri { a, b, c, min, max });
            let (x0, x1) = (cell_of(min[0]), cell_of(max[0]));
            let (z0, z1) = (cell_of(min[2]), cell_of(max[2]));
            let cells = (x1 - x0 + 1) as i64 * (z1 - z0 + 1) as i64;
            if cells > MAX_CELLS_PER_TRI {
                world.global.push(id);
                continue;
            }
            for x in x0..=x1 {
                for z in z0..=z1 {
                    world.grid.entry((x, z)).or_default().push(id);
                }
            }
        }
        world
    }

    pub fn triangle_count(&self) -> usize {
        self.tris.len()
    }

    /// Calls `f` for each triangle whose AABB overlaps the sphere's AABB (may repeat ids across
    /// cells; callers tolerate duplicates).
    fn for_each_near(&self, center: Vec3, radius: f32, mut f: impl FnMut(&Tri)) {
        let (x0, x1) = (cell_of(center[0] - radius), cell_of(center[0] + radius));
        let (z0, z1) = (cell_of(center[2] - radius), cell_of(center[2] + radius));
        let overlaps = |t: &Tri| {
            (0..3).all(|i| t.min[i] <= center[i] + radius && t.max[i] >= center[i] - radius)
        };
        let mut seen: Vec<u32> = Vec::new();
        for x in x0..=x1 {
            for z in z0..=z1 {
                if let Some(ids) = self.grid.get(&(x, z)) {
                    for &id in ids {
                        if !seen.contains(&id) {
                            seen.push(id);
                            let t = &self.tris[id as usize];
                            if overlaps(t) {
                                f(t);
                            }
                        }
                    }
                }
            }
        }
        for &id in &self.global {
            let t = &self.tris[id as usize];
            if overlaps(t) {
                f(t);
            }
        }
    }
}

/// Closest point on triangle `abc` to point `p`.
pub fn closest_point_on_triangle(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    let ab = sub(b, a);
    let ac = sub(c, a);
    let ap = sub(p, a);
    let d1 = dot(ab, ap);
    let d2 = dot(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = sub(p, b);
    let d3 = dot(ab, bp);
    let d4 = dot(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return add(a, scale(ab, d1 / (d1 - d3)));
    }
    let cp = sub(p, c);
    let d5 = dot(ab, cp);
    let d6 = dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return add(a, scale(ac, d2 / (d2 - d6)));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return add(b, scale(sub(c, b), w));
    }
    let denom = 1.0 / (va + vb + vc);
    add(a, add(scale(ab, vb * denom), scale(ac, vc * denom)))
}

/// Vertical capsule approximated by a stack of spheres.
#[derive(Debug, Clone, Copy)]
pub struct Capsule {
    pub radius: f32,
    pub height: f32,
}

impl Capsule {
    const SAMPLES: usize = 4;

    fn sphere_centers(&self, feet: Vec3) -> [Vec3; Self::SAMPLES] {
        let span = (self.height - 2.0 * self.radius).max(0.0);
        let mut out = [feet; Self::SAMPLES];
        for (i, c) in out.iter_mut().enumerate() {
            let t = i as f32 / (Self::SAMPLES - 1) as f32;
            *c = [feet[0], feet[1] + self.radius + span * t, feet[2]];
        }
        out
    }
}

/// Result of one push-out pass.
#[derive(Debug, Clone, Default)]
pub struct Contacts {
    /// Unit normals of surfaces the capsule was pushed away from.
    pub normals: Vec<Vec3>,
    /// Total distance the capsule was displaced.
    pub pushed: f32,
}

impl Contacts {
    /// True when a sufficiently flat upward-facing surface was touched.
    pub fn grounded(&self, min_ny: f32) -> bool {
        self.normals.iter().any(|n| n[1] >= min_ny)
    }
}

/// Pushes `feet` out of penetrating triangles. Returns the corrected position and contacts.
pub fn resolve_capsule(
    world: &CollisionWorld,
    capsule: Capsule,
    mut feet: Vec3,
) -> (Vec3, Contacts) {
    let mut contacts = Contacts::default();
    let r = capsule.radius;
    for _ in 0..4 {
        let mut moved = false;
        for i in 0..Capsule::SAMPLES {
            let center = capsule.sphere_centers(feet)[i];
            let mut push_acc: Option<(Vec3, f32)> = None;
            world.for_each_near(center, r, |t| {
                let q = closest_point_on_triangle(center, t.a, t.b, t.c);
                let d = sub(center, q);
                let dist = length(d);
                if !dist.is_finite() || dist >= r - 1e-4 {
                    return;
                }
                let n = if dist > 1e-6 {
                    scale(d, 1.0 / dist)
                } else {
                    let tn = normalize(cross(sub(t.b, t.a), sub(t.c, t.a)));
                    if tn == [0.0; 3] {
                        return;
                    }
                    tn
                };
                let depth = r - dist;
                if push_acc.is_none_or(|(_, best)| depth > best) {
                    push_acc = Some((n, depth));
                }
            });
            if let Some((n, depth)) = push_acc {
                feet = add(feet, scale(n, depth));
                contacts.normals.push(n);
                contacts.pushed += depth;
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    (feet, contacts)
}

#[cfg(test)]
pub(crate) fn test_floor(half: f32, y: f32) -> CollisionWorld {
    CollisionWorld::new([
        [[-half, y, -half], [half, y, -half], [half, y, half]],
        [[-half, y, -half], [half, y, half], [-half, y, half]],
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAP: Capsule = Capsule {
        radius: 0.4,
        height: 1.8,
    };

    #[test]
    fn closest_point_regions() {
        let (a, b, c) = ([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
        let q = closest_point_on_triangle([0.2, 1.0, 0.2], a, b, c);
        assert!((q[0] - 0.2).abs() < 1e-5 && q[1] == 0.0 && (q[2] - 0.2).abs() < 1e-5);
        assert_eq!(closest_point_on_triangle([-1.0, 0.0, -1.0], a, b, c), a);
        assert_eq!(closest_point_on_triangle([3.0, 0.0, -1.0], a, b, c), b);
        let e = closest_point_on_triangle([1.0, 0.0, 1.0], a, b, c);
        assert!((e[0] - 0.5).abs() < 1e-5 && (e[2] - 0.5).abs() < 1e-5);
    }

    #[test]
    fn capsule_standing_on_floor_is_unmoved_and_grounded() {
        let w = test_floor(50.0, 0.0);
        let (p, c) = resolve_capsule(&w, CAP, [1.0, 0.0, 1.0]);
        assert_eq!(p, [1.0, 0.0, 1.0]);
        assert!(c.normals.is_empty());
    }

    #[test]
    fn capsule_sunk_into_floor_is_pushed_up() {
        let w = test_floor(50.0, 0.0);
        let (p, c) = resolve_capsule(&w, CAP, [0.0, -0.2, 0.0]);
        assert!((p[1] - 0.0).abs() < 1e-3, "y={}", p[1]);
        assert!(c.grounded(0.7));
    }

    #[test]
    fn capsule_is_pushed_out_of_wall() {
        // Wall at x = 2 facing -X.
        let w = CollisionWorld::new([
            [[2.0, 0.0, -5.0], [2.0, 4.0, -5.0], [2.0, 4.0, 5.0]],
            [[2.0, 0.0, -5.0], [2.0, 4.0, 5.0], [2.0, 0.0, 5.0]],
        ]);
        let (p, c) = resolve_capsule(&w, CAP, [1.8, 0.5, 0.0]);
        assert!((p[0] - 1.6).abs() < 1e-3, "x={}", p[0]);
        assert!(!c.grounded(0.7));
        assert!(c.normals.iter().all(|n| n[0] < -0.99));
    }

    #[test]
    fn degenerate_triangles_are_dropped() {
        let w = CollisionWorld::new([[[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]]]);
        assert_eq!(w.triangle_count(), 0);
    }
}
