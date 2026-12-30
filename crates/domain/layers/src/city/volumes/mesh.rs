//! The meshes of volumes between a floor and a ceiling (airspace, corridors, range rings): each polygon's prism
//! (`shapes::triangulate_in`: its ceiling, its floor and its walls, cut along a grid), its rings first cut into short
//! edges so that a wall standing on the relief follows it. Positions are kept relative to an origin, in two parts, as
//! the layers drawn over the ground read them; each vertex keeps its polygon's feature and its level (0 the floor, 1 the
//! ceiling)

use glam::DVec2;
use isard_graphic_engine::scene::shapes::{Polygons, Vertex, polygon_rings, square_for, triangulate_in};

/// Edges of a ring per side of a grid square at most: a wall over the relief follows it at that step
const EDGES_PER_SQUARE: f64 = 4.0;
/// Squares across the volumes' extent: their ceilings and floors cut that finely (over the relief, the step their caps
/// follow it at)
const CAP_SQUARES: f64 = 4.0;

/// A vertex as uploaded (28 bytes): its offset from the mesh's origin in two parts, its feature, its level, the sea
/// level there
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct VolumeVertex {
    /// Mercator offset from the origin, rounded to f32
    pub hi: [f32; 2],
    /// What the rounding left out
    pub lo: [f32; 2],
    /// The feature of its polygon
    pub feature: u32,
    /// 0: on the floor, 1: on the ceiling
    pub level: f32,
    /// Metres of the sea level above the ellipsoid there, 0 until the relief is raised by the geoid
    /// (`VolumeMesh::raise`)
    pub sea: f32,
}

/// The triangles of every volume, their origin and their Mercator bounds
#[derive(Debug, Default)]
pub struct VolumeMesh {
    /// The floors', ceilings' and walls' vertices
    pub vertices: Vec<VolumeVertex>,
    /// Three indices a triangle
    pub indices: Vec<u32>,
    /// The origin of the offsets: the bounds' center
    pub origin: DVec2,
    /// Lower Mercator bound of the points
    pub min: DVec2,
    /// Upper Mercator bound
    pub max: DVec2,
}

impl VolumeMesh {
    /// Writes in each vertex the sea level there: the geoid's height above the ellipsoid if `raised`, else 0
    pub fn raise(&mut self, raised: bool) {
        for vertex in &mut self.vertices {
            let offset = DVec2::new(
                f64::from(vertex.hi[0]) + f64::from(vertex.lo[0]),
                f64::from(vertex.hi[1]) + f64::from(vertex.lo[1]),
            );
            let at = isard_geodesy::crs::lon_lat(self.origin + offset);

            vertex.sea = if raised {
                isard_geodesy::geoid::height(at.x, at.y) as f32
            } else {
                0.0
            };
        }
    }
}

/// The rings of `polygons` cut into edges of `step` (Mercator) at most (`Polygons::rings` gives them without their
/// closing point)
fn densified(polygons: &Polygons, step: f64) -> (Vec<DVec2>, Vec<u32>, Vec<u32>) {
    let mut points = Vec::new();
    let mut ring_start = Vec::new();
    let mut polygon_start = Vec::new();

    for rings in polygon_rings(polygons) {
        polygon_start.push(ring_start.len() as u32);
        for ring in polygons.rings(rings) {
            ring_start.push(points.len() as u32);
            for (i, &a) in ring.iter().enumerate() {
                let b = ring[(i + 1) % ring.len()];
                let cuts = ((b - a).length() / step).ceil().clamp(1.0, 4096.0) as usize;

                points.extend((0..cuts).map(|k| a.lerp(b, k as f64 / cuts as f64)));
            }
        }
    }
    ring_start.push(points.len() as u32);
    polygon_start.push(ring_start.len().saturating_sub(1) as u32);

    (points, ring_start, polygon_start)
}

/// The volumes' mesh: `polygons` (Mercator) each the volume of `feature[polygon]`
#[must_use]
pub fn volume_mesh(polygons: &Polygons, feature: &[u32]) -> VolumeMesh {
    let (min, max) = polygons
        .points
        .iter()
        .filter(|p| p.is_finite())
        .fold((DVec2::INFINITY, DVec2::NEG_INFINITY), |(lo, hi), &p| {
            (lo.min(p), hi.max(p))
        });

    if !min.is_finite() || !max.is_finite() {
        return VolumeMesh::default();
    }

    let square = square_for(min, max) / CAP_SQUARES;
    let (points, ring_start, polygon_start) = densified(polygons, square / EDGES_PER_SQUARE);
    let mesh = triangulate_in(
        &Polygons {
            points: &points,
            ring_start: &ring_start,
            polygon_start: &polygon_start,
        },
        square,
    );
    let origin = (min + max) * 0.5;
    let vertices = mesh
        .vertices
        .iter()
        .map(|v: &Vertex| {
            let offset = v.position() - origin;
            let (hx, lx) = isard_graphic_engine::scene::split(offset.x);
            let (hy, ly) = isard_graphic_engine::scene::split(offset.y);

            VolumeVertex {
                hi: [hx, hy],
                lo: [lx, ly],
                feature: feature.get(v.feature as usize).copied().unwrap_or(0),
                level: v.level,
                sea: 0.0,
            }
        })
        .collect();

    VolumeMesh {
        vertices,
        indices: mesh.indices,
        origin,
        min,
        max,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DVec3;

    /// A square of 0.01 Mercator (some 400 km), its feature 7
    fn square() -> VolumeMesh {
        let points = [
            DVec2::new(0.5, 0.3),
            DVec2::new(0.51, 0.3),
            DVec2::new(0.51, 0.31),
            DVec2::new(0.5, 0.31),
        ];

        volume_mesh(
            &Polygons {
                points: &points,
                ring_start: &[0, 4],
                polygon_start: &[0, 1],
            },
            &[7],
        )
    }

    #[test]
    fn a_corridor_that_turns_back_has_its_ceiling_over_its_whole_width() {
        use super::super::shapes::corridor;
        use isard_geodesy::{body::Body, crs::mercator};

        let line = [0.0, 0.1, 0.0].map(|lon| DVec2::new(lon, 45.0));
        let ring = corridor(&Body::EARTH, &line, 1000.0);
        let points: Vec<DVec2> = ring[..ring.len() - 1].iter().map(|p| mercator(p.x, p.y)).collect();
        let mesh = volume_mesh(
            &Polygons {
                points: &points,
                ring_start: &[0, points.len() as u32],
                polygon_start: &[0, 1],
            },
            &[0],
        );
        let covered = |lon: f64, lat: f64| {
            let p = mercator(lon, lat) - mesh.origin;

            mesh.indices.as_chunks::<3>().0.iter().any(|t| {
                let corners = t.map(|i| &mesh.vertices[i as usize]);
                let [a, b, c] = corners.map(|v| DVec2::new(f64::from(v.hi[0]), f64::from(v.hi[1])));
                let sides = [
                    (b - a).perp_dot(p - a),
                    (c - b).perp_dot(p - b),
                    (a - c).perp_dot(p - c),
                ];

                corners.iter().all(|v| v.level > 0.5)
                    && (sides.iter().all(|&s| s >= 0.0) || sides.iter().all(|&s| s <= 0.0))
                    && (b - a).perp_dot(c - a).abs() > 1e-14
            })
        };

        // 400 m on each side, in the middle and near where it turns
        for lon in [0.05, 0.09] {
            assert!(covered(lon, 45.0036) && covered(lon, 44.9964), "{lon}");
        }
    }

    #[test]
    fn the_sea_level_is_the_geoid_s_at_each_vertex_or_0() {
        let [paris, grenoble] =
            [[2.3522, 48.8566], [5.7245, 45.1885]].map(|[lon, lat]| isard_geodesy::crs::mercator(lon, lat));
        let mut mesh = volume_mesh(
            &Polygons {
                points: &[paris, grenoble, DVec2::new(paris.x, grenoble.y)],
                ring_start: &[0, 3],
                polygon_start: &[0, 1],
            },
            &[0],
        );

        mesh.raise(true);

        let at = |m: DVec2| {
            let offset = m - mesh.origin;
            let near = |v: &&VolumeVertex| (f64::from(v.hi[0]) - offset.x).hypot(f64::from(v.hi[1]) - offset.y) < 1e-7;

            mesh.vertices.iter().find(near).expect("a corner").sea
        };

        // RAF20 through PROJ's `cct +proj=vgridshift +grids=fr_ign_RAF20.tif`, one node in four kept here: within 0.33 m
        assert!((at(paris) - 43.79).abs() < 0.33, "{}", at(paris));
        assert!((at(grenoble) - 50.54).abs() < 0.33, "{}", at(grenoble));
        mesh.raise(false);
        assert!(mesh.vertices.iter().all(|v| v.sea == 0.0));
    }

    #[test]
    fn a_prism_of_floor_ceiling_and_walls_relative_to_its_center() {
        let mesh = square();

        assert!((mesh.origin - DVec2::new(0.505, 0.305)).length() < 1e-12);
        assert_eq!(mesh.indices.len() % 3, 0);

        // The volume its triangles enclose, turned outwards (the divergence theorem): a square of 0.01 a level high.
        // Without the walls, or with some turned inwards, it is less
        let volume: f64 = mesh
            .indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|corners| {
                let [a, b, c] = corners.map(|i| {
                    let v = mesh.vertices[i as usize];

                    DVec3::new(
                        f64::from(v.hi[0]) + f64::from(v.lo[0]),
                        f64::from(v.hi[1]) + f64::from(v.lo[1]),
                        f64::from(v.level),
                    )
                });

                a.dot(b.cross(c)) / 6.0
            })
            .sum();

        assert!((volume - 0.01 * 0.01).abs() < 1e-9, "{volume}");
        assert!(mesh.vertices.iter().all(|v| v.feature == 7));
        assert!(mesh.vertices.iter().any(|v| v.level == 0.0));
        assert!(mesh.vertices.iter().any(|v| v.level > 0.5));
        // The offsets within half the square of the center, their two parts adding up
        assert!(
            mesh.vertices
                .iter()
                .all(|v| (f64::from(v.hi[0]) + f64::from(v.lo[0])).abs() <= 0.005 + 1e-9)
        );
    }

    /// The wall triangles along the south side of `square` (y = 0.3, offset -0.005), each corner its offset along x and
    /// its level: those with corners on the floor and on the ceiling
    fn south_wall(mesh: &VolumeMesh) -> Vec<[DVec2; 3]> {
        let triangles = mesh.indices.as_chunks::<3>().0;

        triangles
            .iter()
            .map(|corners| corners.map(|i| mesh.vertices[i as usize]))
            .filter(|corners| corners.iter().any(|v| v.level == 0.0) && corners.iter().any(|v| v.level > 0.5))
            .filter(|corners| {
                corners
                    .iter()
                    .all(|v| (f64::from(v.hi[1]) + f64::from(v.lo[1]) + 0.005).abs() < 1e-9)
            })
            .map(|corners| corners.map(|v| DVec2::new(f64::from(v.hi[0]) + f64::from(v.lo[0]), f64::from(v.level))))
            .collect()
    }

    #[test]
    fn its_walls_go_from_floor_to_ceiling_in_short_edges_to_follow_the_relief() {
        let mesh = square();
        let wall = south_wall(&mesh);
        // 0.01 long and a level high, nothing missing and nothing twice
        let area: f64 = wall.iter().map(|[a, b, c]| (b - a).perp_dot(c - a).abs() / 2.0).sum();

        assert!((area - 0.01).abs() < 1e-9, "{area}");

        // Each piece shorter than a sixteenth of the side: the relief is followed between its corners
        for corners in &wall {
            let along = corners.map(|corner| corner.x);
            let length =
                along.iter().copied().fold(f64::MIN, f64::max) - along.iter().copied().fold(f64::MAX, f64::min);

            assert!(length < 0.01 / 16.0, "{length}");
        }

        // The floor's vertices along the south side (y = 0.3, offset -0.005): many, not its two corners alone
        let south = mesh
            .vertices
            .iter()
            .filter(|v| v.level == 0.0 && (f64::from(v.hi[1]) + f64::from(v.lo[1]) + 0.005).abs() < 1e-9)
            .count();

        assert!(south > 16, "{south}");
    }

    #[test]
    fn nothing_from_no_points() {
        let mesh = volume_mesh(
            &Polygons {
                points: &[],
                ring_start: &[0],
                polygon_start: &[0],
            },
            &[],
        );

        assert_eq!(mesh.indices, [0_u32; 0]);
    }
}
