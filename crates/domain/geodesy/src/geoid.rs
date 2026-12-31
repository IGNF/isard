//! Height of the geoid above the WGS 84 ellipsoid over France, mainland and overseas, from the IGN's grids: RAF20 for
//! mainland France (RGF93 v2b to NGF-IGN69), RAC23 for Corsica (to NGF-IGN78), and those of the Antilles, French
//! Guiana, Réunion, Mayotte and Saint Pierre and Miquelon to the altitudes of each territory. The IGN's terrain model
//! gives altitudes and 3D Tiles ellipsoidal heights: adding the geoid height to the altitudes puts both on the same
//! surface (about 45 m apart in France, -40 m in the Antilles).
//!
//! `data/geoid/grids.json`: the grids, their territory, PROJ grid, datum and geometry, read when the crate is built
//! (`build.rs`): a grid is added or replaced there and in its file, no code. `data/geoid/*.bin`: nodes of PROJ's
//! `fr_ign_*.tif` grids (converted by IGN, Licence Ouverte), every few ones, in centimetres, northern row first, each
//! as its difference from the plane of its west, north and north-west neighbours (from its west one on the first row,
//! its north one in the first column), zigzagged in 7-bit groups (LEB128): small numbers on a smooth surface, most of
//! them a byte, 13 KB gzipped for all. Made by `scripts/dev/geoid.ts`, decoded at the first call. Bilinear
//! interpolation of them stays within 0.33 m of the full grid for RAF20 (every fourth node), within 0.1 m elsewhere.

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

    /// The box around two
    fn joined(&self, other: &Self) -> Self {
        Self {
            west: self.west.min(other.west),
            east: self.east.max(other.east),
            south: self.south.min(other.south),
            north: self.north.max(other.north),
        }
    }

    /// The boxes of grids, those in reach of one another joined: the Antilles in one, Corsica in another, rather than
    /// one over the Atlantic and the south of France
    fn of_regions(grids: &[Grid]) -> Vec<Self> {
        let mut regions: Vec<Self> = Vec::new();

        for Grid { bounds, .. } in grids {
            match regions.iter_mut().find(|region| region.apart(bounds) < MARGIN + FADE) {
                Some(region) => *region = region.joined(bounds),
                None => regions.push(*bounds),
            }
        }

        regions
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

// The grids of `data/geoid/grids.json` (`TERRITORY_SOURCES`, `ISLAND_SOURCES`) and their margins (`MARGIN`, `FADE`,
// `ISLAND_EDGE`), written by build.rs
#[expect(clippy::unreadable_literal, reason = "the manifest's numbers as JSON writes them")]
mod grids {
    use super::Source;

    include!(concat!(env!("OUT_DIR"), "/geoid_grids.rs"));
}

use grids::{FADE, ISLAND_EDGE, ISLAND_SOURCES, MARGIN, TERRITORY_SOURCES};

/// A geoid grid, as its manifest describes it (`data/geoid/grids.json`)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GeoidGrid {
    /// Its name (its file, `data/geoid/<name>.bin`)
    pub name: &'static str,
    /// The territory it covers
    pub territory: &'static str,
    /// The PROJ grid it is made from (`fr_ign_*.tif`), its reference values
    pub proj: &'static str,
    /// The datum of the altitudes it lifts, as the IGN names it (`IGN 1989`)
    pub datum: &'static str,
    /// Their vertical CRS's EPSG code
    pub vertical_code: u32,
    /// Its name in EPSG (`Reunion 1989`), which a file's WKT gives
    pub vertical_name: &'static str,
    /// Laid over a territory's grid (an island with altitudes of its own), else a territory's
    pub island: bool,
    /// The largest error of its kept nodes, interpolated, against the full grid (metres)
    pub max_error_metres: f64,
}

/// The grids embedded, the territories' first
#[must_use]
pub fn grids() -> &'static [GeoidGrid] {
    &grids::GRIDS
}

/// The grids decoded
struct Grids {
    /// Of `TERRITORY_SOURCES`
    territories: Vec<Grid>,
    /// Of `ISLAND_SOURCES`
    islands: Vec<Grid>,
    /// The boxes of the islands' grids, by region: a place outside them skips the islands at once
    islands_regions: Vec<Bounds>,
}

static GRIDS: LazyLock<Grids> = LazyLock::new(|| {
    let islands: Vec<Grid> = ISLAND_SOURCES.iter().map(Grid::decode).collect();

    Grids {
        territories: TERRITORY_SOURCES.iter().map(Grid::decode).collect(),
        islands_regions: Bounds::of_regions(&islands),
        islands,
    }
});

/// 0 to 1 with no slope at either end
fn smoothstep(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);

    t * t * (3.0 - 2.0 * t)
}

/// Geoid height (m) above the ellipsoid at a longitude and latitude (degrees). Inside a grid, its value; outside, the
/// value of its nearest edge, held over `MARGIN` degrees then faded to 0 over `FADE` degrees, the grids in reach
/// weighed by their fade over the square of their distance (continuous everywhere, the nearest grid at its edge); 0
/// away from France and for non-finite input. Past the grids these are not the geoid's heights: the values held and
/// faded are isard's own choice, so that the relief has no step there, and 0 can be tens of metres off
#[must_use]
pub fn height(lon: f64, lat: f64) -> f64 {
    if !lon.is_finite() || !lat.is_finite() {
        return 0.0;
    }

    let near_islands = GRIDS.islands_regions.iter().any(|region| region.contains(lon, lat));
    let islands: &[Grid] = if near_islands { &GRIDS.islands } else { &[] };

    height_among(islands.iter(), lon, lat)
}

/// Whether a grid covers a place: `height` is the geoid's there
#[must_use]
pub fn covers(lon: f64, lat: f64) -> bool {
    GRIDS
        .territories
        .iter()
        .chain(&GRIDS.islands)
        .any(|grid| grid.bounds.contains(lon, lat))
}

/// The geoid over a box of longitudes and latitudes (degrees), its islands' grids chosen once: for many places close to
/// one another (a relief tile's pixels)
pub struct GeoidOver {
    islands: Vec<&'static Grid>,
}

impl GeoidOver {
    /// None when every height is 0 there: no grid in reach
    #[must_use]
    pub fn new(west: f64, south: f64, east: f64, north: f64) -> Option<Self> {
        let bounds = Bounds {
            west,
            east,
            south,
            north,
        };
        let grids = &*GRIDS;
        let reached = grids
            .territories
            .iter()
            .any(|grid| grid.bounds.apart(&bounds) < MARGIN + FADE);

        reached.then(|| Self {
            islands: grids
                .islands
                .iter()
                .filter(|island| island.bounds.apart(&bounds) <= 0.0)
                .collect(),
        })
    }

    /// The geoid height (m) at a place of the box (degrees, finite), as `height` gives it
    #[must_use]
    pub fn height(&self, lon: f64, lat: f64) -> f64 {
        height_among(self.islands.iter().copied(), lon, lat)
    }
}

/// The height at a place, the islands' grids laid over the territories'. From the last laid to the first, each hides
/// what is below it by its weight: where it hides all, nothing below is read
#[inline]
fn height_among(islands: impl DoubleEndedIterator<Item = &'static Grid>, lon: f64, lat: f64) -> f64 {
    let (mut height, mut seen) = (0.0, 1.0);

    for island in islands.rev() {
        let weight = smoothstep(island.bounds.inside(lon, lat) / ISLAND_EDGE);

        if weight > 0.0 {
            height += seen * weight * island.value(lon, lat);
            seen *= 1.0 - weight;
        }
        if seen <= 0.0 {
            return height;
        }
    }

    height + seen * height_from_territories(&GRIDS.territories, lon, lat)
}

/// The height of the territories' `grids` at a place: that of the grid it is in, else those in reach blended
fn height_from_territories(grids: &[Grid], lon: f64, lat: f64) -> f64 {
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
mod manifest;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges() {
        // Each grid's north-west node, its edge held within the margin where no other grid is near
        for grid in &GRIDS.territories {
            assert!(
                (height(grid.bounds.west, grid.bounds.north) - grid.node(0, 0)).abs() < 1e-9,
                "{}",
                grid.bounds.west
            );
        }

        assert!((height(-5.5, 51.5) - 53.87).abs() < 0.01);
        assert!((height(9.0, 41.1) - GRIDS.territories[0].value(8.5, 42.0)).abs() < 1e-9);
        assert!((height(55.14 - 0.5, -21.0) - height(55.14, -21.0)).abs() < 1e-9);
        assert!((height(-57.0, 47.0) - height(-56.52, 47.0)).abs() < 1e-9);

        // An island's grid meets the one below at its edge, and is its own at its middle
        for island in &GRIDS.islands {
            let Bounds {
                west,
                east,
                south,
                north,
            } = island.bounds;
            let (lon, lat) = (f64::midpoint(west, east), f64::midpoint(south, north));

            assert!((height(west, north) - height_from_territories(&GRIDS.territories, west, north)).abs() < 1e-9);
            assert!((height(lon, lat) - island.value(lon, lat)).abs() < 1e-9);
        }

        // A box reached where a grid is in reach of it, and only there
        let reaches = |west, south, east, north| GeoidOver::new(west, south, east, north).is_some();

        assert!(
            reaches(9.0, 41.0, 12.4, 45.0) && reaches(-58.0, 10.0, -57.0, 20.0) && reaches(58.0, -25.0, 59.0, -15.0)
        );
        assert!(!reaches(-30.0, 30.0, -20.0, 40.0) && !reaches(60.0, -25.0, 61.0, -15.0));
        assert!(height(12.49, 45.0) > 0.0 && height(59.9, -21.0) > 0.0);

        // Nothing far from France, nor for non-finite input
        assert!(height(-40.0, 0.0).abs() < f64::EPSILON && height(100.0, 30.0).abs() < f64::EPSILON);
        assert!(height(f64::NAN, 45.0).abs() < f64::EPSILON && height(2.0, f64::INFINITY).abs() < f64::EPSILON);
    }

    #[test]
    fn a_box_gives_the_heights_of_its_places() {
        // Across Corsica's edges, over the Antilles' islands, in the Alps
        for (west, south) in [(8.3, 41.1), (9.3, 42.9), (-61.4, 15.7), (6.8, 45.8)] {
            let over = GeoidOver::new(west, south, west + 0.6, south + 0.6).unwrap();

            for i in 0..=30 {
                for j in 0..=30 {
                    let (lon, lat) = (west + 0.02 * f64::from(i), south + 0.02 * f64::from(j));

                    assert!((over.height(lon, lat) - height(lon, lat)).abs() < 1e-12, "{lon} {lat}");
                }
            }
        }
    }

    /// No jump between two places `step` apart larger than `most` along a line from `from`, `steps` times
    fn assert_continuous(from: (f64, f64), step: (f64, f64), steps: u32, most: f64) {
        let mut previous = height(from.0, from.1);

        for i in 1..=steps {
            let (lon, lat) = (from.0 + f64::from(i) * step.0, from.1 + f64::from(i) * step.1);
            let h = height(lon, lat);

            assert!((h - previous).abs() < most, "{lon} {lat}: step {}", h - previous);
            previous = h;
        }
    }

    #[test]
    fn continuous_everywhere() {
        // Small steps along lines crossing the grids, their margin and the fade: no jump larger than the slope allows
        // (0.28 m a step at most, at 6° W, 39.49° N). A grid's edge without its fade would jump at once by the metres
        // between two references, as Corsica's below
        for lat in [30.0, 38.5, 41.0, 45.0, 51.5, 52.0, 56.0] {
            assert_continuous((-15.0, lat), (0.01, 0.0), 3000, 0.5);
        }

        for lon in [-12.0, -6.0, 0.0, 8.3, 10.0, 13.0] {
            assert_continuous((lon, 34.0), (0.0, 0.01), 2400, 0.5);
        }

        // Corsica's grid, finer steps across its edges at sea, where it stands up to 3 m above the mainland's
        // (0.35 m a step at most, at sea, at 9.743° E, 43° N)
        for lat in [41.25, 42.0, 42.5, 43.0] {
            assert_continuous((8.0, lat), (0.001, 0.0), 2000, 0.4);
        }
        for lon in [8.45, 9.0, 9.5] {
            assert_continuous((lon, 41.0), (0.0, 0.001), 2500, 0.4);
        }
        // Overseas, finer steps across each grid and the islands' edges: the Antilles, French Guiana, Réunion,
        // Mayotte, Saint Pierre and Miquelon (0.09 m a step at most, east of Guadeloupe)
        for lat in [
            14.3, 14.6, 15.0, 15.85, 15.9, 16.0, 16.3, 16.589, 17.9, 18.0, 18.1, 20.0,
        ] {
            assert_continuous((-66.0, lat), (0.001, 0.0), 7000, 0.12);
        }

        for lon in [-63.1, -62.95, -62.85, -62.0, -61.7, -61.6, -61.3, -61.1, -61.0, -60.9] {
            assert_continuous((lon, 12.0), (0.0, 0.001), 8000, 0.12);
        }

        for (from, step) in [
            ((-58.0, 2.0), (0.001, 0.001)),
            ((-55.5, 6.5), (0.001, -0.001)),
            ((54.0, -20.0), (0.001, -0.0005)),
            ((55.0, -21.5), (0.0005, 0.001)),
            ((44.0, -12.0), (0.001, -0.0005)),
            ((-57.5, 46.0), (0.0005, 0.001)),
        ] {
            assert_continuous(from, step, 4000, 0.12);
        }
    }
}
