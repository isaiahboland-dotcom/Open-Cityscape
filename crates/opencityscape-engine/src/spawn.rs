//! Player spawn-point resolution from world entities.

use se1_import::wld::{WldFile, ENF_DELETED};

use crate::math::Vec3;

#[derive(Debug, Clone, PartialEq)]
pub enum SpawnSource {
    /// A `PlayerMarker` entity with the given entity id.
    PlayerMarker(u32),
    /// Center of the first sector that has solid geometry.
    SectorCenter,
    /// No markers and no geometry: world origin.
    Origin,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpawnPoint {
    pub position: Vec3,
    pub heading_deg: f32,
    pub source: SpawnSource,
}

/// Minimal entity view used for spawn selection (decoupled from the full `.wld` entity record).
#[derive(Debug, Clone)]
pub struct SpawnCandidate<'a> {
    pub entity_id: u32,
    pub class_file: &'a str,
    pub position: Vec3,
    pub heading_deg: f32,
    pub deleted: bool,
}

/// True for `Classes\PlayerMarker.ecl` in any case or path-separator style.
pub fn is_player_marker(class_file: &str) -> bool {
    class_file
        .rsplit(['\\', '/'])
        .next()
        .is_some_and(|name| name.eq_ignore_ascii_case("PlayerMarker.ecl"))
}

/// Picks the first live `PlayerMarker` (lowest entity id), else `sector_center`, else the origin.
pub fn pick_spawn(candidates: &[SpawnCandidate<'_>], sector_center: Option<Vec3>) -> SpawnPoint {
    let marker = candidates
        .iter()
        .filter(|c| !c.deleted && is_player_marker(c.class_file))
        .filter(|c| c.position.iter().all(|v| v.is_finite()))
        .min_by_key(|c| c.entity_id);
    if let Some(m) = marker {
        return SpawnPoint {
            position: m.position,
            heading_deg: m.heading_deg,
            source: SpawnSource::PlayerMarker(m.entity_id),
        };
    }
    match sector_center {
        Some(c) => SpawnPoint {
            position: c,
            heading_deg: 0.0,
            source: SpawnSource::SectorCenter,
        },
        None => SpawnPoint {
            position: [0.0; 3],
            heading_deg: 0.0,
            source: SpawnSource::Origin,
        },
    }
}

pub fn resolve_spawn(wld: &WldFile, sector_center: Option<Vec3>) -> SpawnPoint {
    let candidates: Vec<SpawnCandidate<'_>> = wld
        .entities
        .iter()
        .map(|e| SpawnCandidate {
            entity_id: e.entity_id,
            class_file: &e.class_file,
            position: e.placement.position,
            heading_deg: e.placement.angles[0],
            deleted: (e.flags & ENF_DELETED) != 0,
        })
        .collect();
    pick_spawn(&candidates, sector_center)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand<'a>(id: u32, class: &'a str, x: f32, deleted: bool) -> SpawnCandidate<'a> {
        SpawnCandidate {
            entity_id: id,
            class_file: class,
            position: [x, 1.0, 2.0],
            heading_deg: 45.0,
            deleted,
        }
    }

    #[test]
    fn marker_detection_is_case_and_separator_insensitive() {
        assert!(is_player_marker("Classes\\PlayerMarker.ecl"));
        assert!(is_player_marker("CLASSES/PLAYERMARKER.ECL"));
        assert!(!is_player_marker("Classes\\EnemyMarker.ecl"));
        assert!(!is_player_marker("Classes\\PlayerMarkerX.ecl"));
    }

    #[test]
    fn lowest_live_marker_wins() {
        let c = [
            cand(9, "Classes\\PlayerMarker.ecl", 9.0, false),
            cand(3, "Classes\\PlayerMarker.ecl", 3.0, true),
            cand(5, "Classes\\PlayerMarker.ecl", 5.0, false),
            cand(1, "Classes\\Light.ecl", 1.0, false),
        ];
        let s = pick_spawn(&c, Some([100.0; 3]));
        assert_eq!(s.source, SpawnSource::PlayerMarker(5));
        assert_eq!(s.position, [5.0, 1.0, 2.0]);
        assert_eq!(s.heading_deg, 45.0);
    }

    #[test]
    fn falls_back_to_sector_center_then_origin() {
        let c = [cand(1, "Classes\\Light.ecl", 1.0, false)];
        let s = pick_spawn(&c, Some([7.0, 8.0, 9.0]));
        assert_eq!(s.source, SpawnSource::SectorCenter);
        assert_eq!(s.position, [7.0, 8.0, 9.0]);
        let s = pick_spawn(&c, None);
        assert_eq!(s.source, SpawnSource::Origin);
    }

    #[test]
    fn non_finite_marker_is_skipped() {
        let mut bad = cand(1, "Classes\\PlayerMarker.ecl", 0.0, false);
        bad.position[0] = f32::NAN;
        let s = pick_spawn(&[bad], None);
        assert_eq!(s.source, SpawnSource::Origin);
    }
}
