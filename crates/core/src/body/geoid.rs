//! Height of the geoid above the WGS 84 ellipsoid over France, mainland and overseas, from the IGN's grids: RAF20 for
//! mainland France (RGF93 v2b to NGF-IGN69), and those of the Antilles, French Guiana, Réunion, Mayotte and Saint
//! Pierre and Miquelon to the altitudes of each territory. The IGN's terrain model gives altitudes and 3D Tiles
//! ellipsoidal heights: adding the geoid height to the altitudes puts both on the same surface (about 45 m apart in
//! France, -40 m in the Antilles).
//!
//! `data/geoid/*.bin`: nodes of PROJ's `fr_ign_*.tif` grids (converted by IGN, Licence Ouverte), every few ones, in
//! centimetres, northern row first, each as its difference from the plane of its west, north and north-west neighbours
//! (from its west one on the first row, its north one in the first column), zigzagged in 7-bit groups (LEB128): small
//! numbers on a smooth surface, most of them a byte, 11 KB gzipped for all (25 KB as `i16` heights). Made by
//! `scripts/geoid.ts`, decoded at the first call. Bilinear interpolation of them stays within 0.33 m of the full
//! grid for RAF20 (every fourth node), within 0.1 m overseas.

use std::sync::LazyLock;

/// A box of longitudes and latitudes (degrees)
#[derive(Clone, Copy)]
struct Bounds {
    west: f64,
    east: f64,
    south: f64,
    north: f64,
}

impl Bounds {
    /// Whether a place is in the box, edges included
    fn contains(&self, lon: f64, lat: f64) -> bool {
        (self.west..=self.east).contains(&lon) && (self.south..=self.north).contains(&lat)
    }

    /// Distance from a place outside the box (degrees, the larger of both axes; 0 inside)
    fn outside(&self, lon: f64, lat: f64) -> f64 {
        f64::max(
            (self.west - lon).max(lon - self.east).max(0.0),
            (lat - self.north).max(self.south - lat).max(0.0),
        )
    }

    /// Distance from a place inside the box to its nearest edge (degrees; at most 0 outside)
    fn inside(&self, lon: f64, lat: f64) -> f64 {
        f64::min(
            (lon - self.west).min(self.east - lon),
            (self.north - lat).min(lat - self.south),
        )
    }

    /// Distance between two boxes (degrees, the larger of both axes; 0 when they meet)
    fn apart(&self, other: &Self) -> f64 {
        f64::max(
            (self.west - other.east).max(other.west - self.east).max(0.0),
            (self.south - other.north).max(other.south - self.north).max(0.0),
        )
    }

    /// The box of the bounds of several grids
    fn around(grids: &[Grid]) -> Self {
        grids.iter().map(|grid| grid.bounds).fold(grids[0].bounds, |a, b| Self {
            west: a.west.min(b.west),
            east: a.east.max(b.east),
            south: a.south.min(b.south),
            north: a.north.max(b.north),
        })
    }
}

/// A grid as embedded: its nodes' differences (see the module) and its geometry
struct Source {
    encoded: &'static [u8],
    columns: usize,
    rows: usize,
    /// North-west node (degrees)
    west: f64,
    north: f64,
    /// Node spacing (degrees)
    step_lon: f64,
    step_lat: f64,
}

impl Source {
    /// Numbers in LEB128 bytes: those whose high bit is clear end one
    const fn count(encoded: &[u8]) -> usize {
        let (mut count, mut i) = (0, 0);

        while i < encoded.len() {
            if encoded[i] < 128 {
                count += 1;
            }

            i += 1;
        }

        count
    }

    const fn new(
        encoded: &'static [u8],
        (columns, rows): (usize, usize),
        (west, north): (f64, f64),
        (step_lon, step_lat): (f64, f64),
    ) -> Self {
        assert!(
            Self::count(encoded) == columns * rows,
            "a geoid grid's file and size disagree"
        );

        Self {
            encoded,
            columns,
            rows,
            west,
            north,
            step_lon,
            step_lat,
        }
    }
}

/// A grid of geoid heights, its nodes from its north-west one
struct Grid {
    /// Heights (m), northern row first
    nodes: Vec<f32>,
    columns: usize,
    rows: usize,
    /// Of the nodes
    bounds: Bounds,
    /// Nodes a degree of longitude and of latitude
    per_lon: f64,
    per_lat: f64,
}

impl Grid {
    /// Each node, in centimetres, its difference read and added to the plane of its neighbours already decoded
    fn decode(source: &Source) -> Self {
        let Source {
            encoded,
            columns,
            rows,
            west,
            north,
            step_lon,
            step_lat,
        } = *source;
        let mut cm = vec![0_i32; columns * rows];
        let mut bytes = encoded.iter();

        for i in 0..cm.len() {
            let (mut zigzag, mut shift) = (0_u32, 0);

            for &byte in bytes.by_ref() {
                zigzag |= u32::from(byte & 127) << shift;
                shift += 7;

                if byte < 128 {
                    break;
                }
            }

            let difference = (zigzag >> 1) as i32 ^ -((zigzag & 1) as i32);
            let (c, r) = (i % columns, i / columns);
            let predicted = match (c, r) {
                (0, 0) => 0,
                (_, 0) => cm[i - 1],
                (0, _) => cm[i - columns],
                _ => cm[i - 1] + cm[i - columns] - cm[i - columns - 1],
            };

            cm[i] = predicted + difference;
        }

        Self {
            nodes: cm.into_iter().map(|h| h as f32 / 100.0).collect(),
            columns,
            rows,
            bounds: Bounds {
                west,
                east: west + (columns - 1) as f64 * step_lon,
                south: north - (rows - 1) as f64 * step_lat,
                north,
            },
            per_lon: 1.0 / step_lon,
            per_lat: 1.0 / step_lat,
        }
    }

    fn node(&self, column: usize, row: usize) -> f64 {
        f64::from(self.nodes[row * self.columns + column])
    }

    /// Bilinear value at a place, held at the nearest edge outside the grid
    fn value(&self, lon: f64, lat: f64) -> f64 {
        let Bounds {
            west,
            east,
            south,
            north,
        } = self.bounds;
        let x = (lon.clamp(west, east) - west) * self.per_lon;
        let y = (north - lat.clamp(south, north)) * self.per_lat;
        // Cell corner, kept one node inside so that its right and lower neighbours exist
        let (c, r) = ((x as usize).min(self.columns - 2), (y as usize).min(self.rows - 2));
        let (tx, ty) = (x - c as f64, y - r as f64);
        let top = self.node(c, r) * (1.0 - tx) + self.node(c + 1, r) * tx;
        let bottom = self.node(c, r + 1) * (1.0 - tx) + self.node(c + 1, r + 1) * tx;

        top * (1.0 - ty) + bottom * ty
    }
}

/// The territories' grids, each held beyond its edge over `MARGIN` then faded over `FADE`; mainland France first, where
/// most of the calls are
const SOURCES: [Source; 8] = [
    Source::new(
        include_bytes!("../../data/geoid/raf20.bin"),
        (106, 96),
        (-5.5, 51.5),
        (4.0 / 30.0, 0.1),
    ),
    Source::new(
        include_bytes!("../../data/geoid/guadeloupe.bin"),
        (24, 21),
        (-61.9, 16.589),
        (0.036, 0.036),
    ),
    Source::new(
        include_bytes!("../../data/geoid/martinique.bin"),
        (17, 21),
        (-61.3, 15.0),
        (0.036, 0.036),
    ),
    Source::new(
        include_bytes!("../../data/geoid/saint-martin.bin"),
        (7, 5),
        (-63.2, 18.2),
        (0.05, 0.05),
    ),
    Source::new(
        include_bytes!("../../data/geoid/guyane.bin"),
        (41, 41),
        (-55.0, 6.0),
        (0.1, 0.1),
    ),
    Source::new(
        include_bytes!("../../data/geoid/reunion.bin"),
        (81, 76),
        (55.14, -20.75),
        (0.01, 0.01),
    ),
    Source::new(
        include_bytes!("../../data/geoid/mayotte.bin"),
        (12, 16),
        (44.91, -12.42),
        (0.045, 0.045),
    ),
    Source::new(
        include_bytes!("../../data/geoid/saint-pierre-et-miquelon.bin"),
        (21, 32),
        (-56.52, 47.29),
        (8.0 / 300.0, 8.0 / 300.0),
    ),
];

/// The islands with altitudes of their own next to a grid above (La Désirade, Les Saintes and Marie-Galante by
/// Guadeloupe, Saint-Barthélemy by Saint-Martin), within its margin: each laid over it, faded in across `ISLAND_EDGE`
/// inside its edge
const ISLAND_SOURCES: [Source; 4] = [
    Source::new(
        include_bytes!("../../data/geoid/desirade.bin"),
        (8, 6),
        (-61.15, 16.4),
        (0.03, 0.03),
    ),
    Source::new(
        include_bytes!("../../data/geoid/saintes.bin"),
        (7, 4),
        (-61.7, 15.926),
        (0.042, 0.042),
    ),
    Source::new(
        include_bytes!("../../data/geoid/marie-galante.bin"),
        (12, 12),
        (-61.4, 16.13),
        (0.03, 0.03),
    ),
    Source::new(
        include_bytes!("../../data/geoid/saint-barthelemy.bin"),
        (9, 7),
        (-63.0, 18.025),
        (3.0 / 80.0, 3.0 / 80.0),
    ),
];

/// The grids decoded
struct Grids {
    /// Of `SOURCES`
    around: Vec<Grid>,
    /// Of `ISLAND_SOURCES`
    islands: Vec<Grid>,
    /// The box of the islands' grids: a place outside it skips them at once
    islands_bounds: Bounds,
}

static GRIDS: LazyLock<Grids> = LazyLock::new(|| {
    let islands: Vec<Grid> = ISLAND_SOURCES.iter().map(Grid::decode).collect();

    Grids {
        around: SOURCES.iter().map(Grid::decode).collect(),
        islands_bounds: Bounds::around(&islands),
        islands,
    }
});

/// Beyond a grid, its edge value holds this far (degrees: Corsica's south, the coasts)
const MARGIN: f64 = 1.0;
/// Then fades smoothly to 0 over this distance (degrees): no step in the surface at the border of the grid
const FADE: f64 = 3.0;
/// An island's grid fades in over this distance inside its edge (degrees: at sea, short of the land)
const ISLAND_EDGE: f64 = 0.015;

/// 0 to 1 with no slope at either end
fn smoothstep(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);

    t * t * (3.0 - 2.0 * t)
}

/// Geoid height (m) above the ellipsoid at a longitude and latitude (degrees). Inside a grid, its value; outside, the
/// value of its nearest edge, held over `MARGIN` degrees then faded to 0 over `FADE` degrees, the grids in reach
/// weighed by their fade over the square of their distance (continuous everywhere, the nearest grid at its edge); 0
/// away from France and for non-finite input
#[must_use]
pub fn height(lon: f64, lat: f64) -> f64 {
    if !lon.is_finite() || !lat.is_finite() {
        return 0.0;
    }

    let grids = &*GRIDS;
    let below = around(&grids.around, lon, lat);

    if !grids.islands_bounds.contains(lon, lat) {
        return below;
    }

    grids.islands.iter().fold(below, |below, island| {
        let inside = island.bounds.inside(lon, lat);

        if inside <= 0.0 {
            return below;
        }

        below + (island.value(lon, lat) - below) * smoothstep(inside / ISLAND_EDGE)
    })
}

/// Whether the geoid height can be other than 0 over a box of longitudes and latitudes (degrees): a grid in reach
#[must_use]
pub fn reaches(west: f64, south: f64, east: f64, north: f64) -> bool {
    let bounds = Bounds {
        west,
        east,
        south,
        north,
    };

    GRIDS
        .around
        .iter()
        .any(|grid| grid.bounds.apart(&bounds) < MARGIN + FADE)
}

/// The height of grids at a place: the grid it is in, else those in reach blended
fn around(grids: &[Grid], lon: f64, lat: f64) -> f64 {
    let (mut sum, mut weights, mut fade) = (0.0, 0.0, 0.0_f64);

    // A loop on the path of every pixel of the relief: the first grid the place is in returns at once
    for grid in grids {
        if grid.bounds.contains(lon, lat) {
            return grid.value(lon, lat);
        }

        let outside = grid.bounds.outside(lon, lat);

        if outside < MARGIN + FADE {
            let held = 1.0 - smoothstep((outside - MARGIN) / FADE);
            let weight = held / (outside * outside);

            sum += weight * grid.value(lon, lat);
            weights += weight;
            fade = fade.max(held);
        }
    }

    if weights > 0.0 { fade * sum / weights } else { 0.0 }
}

#[cfg(test)]
mod tests;
