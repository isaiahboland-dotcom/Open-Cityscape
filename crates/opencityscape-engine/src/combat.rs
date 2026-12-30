//! Combat primitives: health constants, AABB bounds, and ray intersection queries.

use crate::math::Vec3;

/// Default maximum health for the player actor.
pub const PLAYER_MAX_HEALTH: f32 = 100.0;

/// Axis-aligned bounding box in world space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aabb {
    pub min: Vec3,
    pub max: Vec3,
}

/// Ray defined by an origin point and direction vector.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ray {
    pub origin: Vec3,
    pub dir: Vec3,
}

/// Intersects `ray` with `aabb` using the slab method, clamped to `[0.0, max_dist]`.
///
/// Returns `Some(t)` for the nearest non-negative hit distance along `ray.dir`, or `None` if the
/// ray misses, hits behind the origin, or exceeds `max_dist`.
pub fn ray_aabb(ray: Ray, aabb: Aabb, max_dist: f32) -> Option<f32> {
    let mut tmin = f32::NEG_INFINITY;
    let mut tmax = f32::INFINITY;

    for i in 0..3 {
        let dir = ray.dir[i];
        if dir.abs() < 1e-8 {
            if ray.origin[i] < aabb.min[i] || ray.origin[i] > aabb.max[i] {
                return None;
            }
        } else {
            let inv = 1.0 / dir;
            let mut t1 = (aabb.min[i] - ray.origin[i]) * inv;
            let mut t2 = (aabb.max[i] - ray.origin[i]) * inv;
            if t1 > t2 {
                std::mem::swap(&mut t1, &mut t2);
            }
            tmin = tmin.max(t1);
            tmax = tmax.min(t2);
            if tmin > tmax {
                return None;
            }
        }
    }

    let t = tmin.max(0.0);
    if tmax >= t && t <= max_dist && t.is_finite() {
        Some(t)
    } else {
        None
    }
}

/// Casts `ray` against a slice of `(actor_index, aabb)` targets and returns the closest hit within
/// `max_dist`.
pub fn cast_ray_actors(ray: Ray, max_dist: f32, targets: &[(usize, Aabb)]) -> Option<(usize, f32)> {
    let mut best: Option<(usize, f32)> = None;
    let mut limit = max_dist;

    for &(idx, aabb) in targets {
        if let Some(t) = ray_aabb(ray, aabb, limit) {
            match best {
                Some((_, best_t)) if t >= best_t => {}
                _ => {
                    best = Some((idx, t));
                    limit = t;
                }
            }
        }
    }

    best
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit_box_at(center: Vec3) -> Aabb {
        Aabb {
            min: [center[0] - 1.0, center[1] - 1.0, center[2] - 1.0],
            max: [center[0] + 1.0, center[1] + 1.0, center[2] + 1.0],
        }
    }

    #[test]
    fn direct_center_hit_returns_expected_distance() {
        let ray = Ray {
            origin: [0.0, 0.0, 0.0],
            dir: [0.0, 0.0, -1.0],
        };
        let aabb = unit_box_at([0.0, 0.0, -5.0]);
        let hit = ray_aabb(ray, aabb, 100.0).expect("expected hit");
        assert!((hit - 4.0).abs() < 1e-5, "expected 4.0, got {hit}");
    }

    #[test]
    fn miss_to_the_side_returns_none() {
        let ray = Ray {
            origin: [0.0, 0.0, 0.0],
            dir: [0.0, 0.0, -1.0],
        };
        let aabb = unit_box_at([3.0, 0.0, -5.0]);
        assert_eq!(ray_aabb(ray, aabb, 100.0), None);
    }

    #[test]
    fn box_behind_ray_origin_returns_none() {
        let ray = Ray {
            origin: [0.0, 0.0, 0.0],
            dir: [0.0, 0.0, -1.0],
        };
        let aabb = unit_box_at([0.0, 0.0, 5.0]);
        assert_eq!(ray_aabb(ray, aabb, 100.0), None);
    }

    #[test]
    fn ray_starting_inside_box_returns_zero() {
        let ray = Ray {
            origin: [0.0, 0.0, 0.0],
            dir: [1.0, 0.0, 0.0],
        };
        let aabb = unit_box_at([0.0, 0.0, 0.0]);
        assert_eq!(ray_aabb(ray, aabb, 100.0), Some(0.0));
    }

    #[test]
    fn axis_aligned_ray_handles_zero_components_without_nan() {
        let aabb = unit_box_at([5.0, 0.0, 0.0]);

        let hit_ray = Ray {
            origin: [0.0, 0.5, -0.5],
            dir: [1.0, 0.0, 0.0],
        };
        let hit = ray_aabb(hit_ray, aabb, 100.0).expect("expected axis-aligned hit");
        assert!(hit.is_finite());
        assert!((hit - 4.0).abs() < 1e-5, "expected 4.0, got {hit}");

        let miss_ray = Ray {
            origin: [0.0, 1.5, 0.0],
            dir: [1.0, 0.0, 0.0],
        };
        assert_eq!(ray_aabb(miss_ray, aabb, 100.0), None);
    }

    #[test]
    fn hit_beyond_max_dist_returns_none() {
        let ray = Ray {
            origin: [0.0, 0.0, 0.0],
            dir: [0.0, 0.0, -1.0],
        };
        let aabb = unit_box_at([0.0, 0.0, -10.0]);
        assert_eq!(ray_aabb(ray, aabb, 8.9), None);
        let hit = ray_aabb(ray, aabb, 9.0).expect("expected hit at max_dist");
        assert!((hit - 9.0).abs() < 1e-5);
    }

    #[test]
    fn cast_ray_actors_picks_closest_overlapping_target() {
        let ray = Ray {
            origin: [0.0, 0.0, 0.0],
            dir: [0.0, 0.0, -1.0],
        };
        let targets = [
            (7, unit_box_at([0.0, 0.0, -8.0])),
            (3, unit_box_at([0.0, 0.0, -5.0])),
            (9, unit_box_at([0.0, 0.0, -6.0])),
            (1, unit_box_at([5.0, 0.0, -2.0])),
        ];
        let (idx, t) = cast_ray_actors(ray, 100.0, &targets).expect("expected closest hit");
        assert_eq!(idx, 3);
        assert!((t - 4.0).abs() < 1e-5, "expected 4.0, got {t}");
    }
}
