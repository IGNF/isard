//! Vector tiles in another tile grid (an OGC API tileset in Lambert-93, in a polar stereographic grid…) recomposed
//! into the Web Mercator tiles the map cuts and draws. Each Mercator tile is made from the source tiles it spans, at
//! the source level of about its size: their features cut to their tile (a source tile's buffer is its neighbour's
//! inside; the edges this adds to a polygon left out of its outline), every point taken through the source's CRS to
//! longitudes and latitudes and into the Mercator tile, then cut to it and its buffer, and the whole written as one
//! tile's bytes (`crate::mvt::writer`), read like any other.
//!
//! Such a source is named by a tile URL template `regrid:<source>/{z}/{x}/{y}` (`Regrid::template`) that carries its
//! own template and its grid, so that whoever downloads a tile (the SDK's workers, the native threads) knows it from
//! its URL alone: the source tiles to read first (`Regrid::sources`), then the tile made of them (`Regrid::tile`). Its
//! CRS is one built into `isard_geodesy`: the workers do not see those an application registers.

use crate::mvt::writer::LayerWriter;
use crate::mvt::{self, GeometryType};
use crate::xyz::reprojection::{Bounds, Matrix, Reprojection};
use crate::xyz::template::grid_tile_url;
use crate::xyz::tile_matrix_set::TileMatrixSet;
use glam::DVec2;
use isard_geodesy::crs::{Crs, lon_lat, mercator};
use isard_graphic_engine::scene::clip::{clip_line, clip_ring};
use isard_system::url::{component, decoded};
use serde::{Deserialize, Serialize};

/// What the URL of a tile of a source in another grid starts with
const SCHEME: &str = "regrid:";
/// The units across a tile made (MVT's usual extent)
const EXTENT: f64 = 4096.0;
/// Tile units kept past each edge of a tile made: lines and outlines go on drawing their width up to the edge
const BUFFER: f64 = 128.0;
/// Source tiles one tile is made from at most: a coarser level beyond
const MAX_SOURCE_TILES: f64 = 16.0;
/// The latitude past which a point is at a pole (degrees): a tenth of a millimetre from it, over the rounding of a
/// projection
const POLE: f64 = 90.0 - 1e-9;
/// Points along each side of a tile projected into the source's CRS for the box it spans
const SAMPLES: usize = 9;

/// A Web Mercator tile: its level, column and row
pub type MercatorTile = (u8, u32, u32);

/// A source in another grid as its URL carries it: its tiles' URL template (`{z}` the matrix's id, `{x}` the column,
/// `{y}` the row from the north) and its grid
#[derive(Serialize, Deserialize)]
struct Described {
    tiles: String,
    grid: TileMatrixSet,
}

/// A source of vector tiles in another grid, ready to make Mercator tiles
#[derive(Debug)]
pub struct Regrid {
    /// Its tiles' URL template
    tiles: String,
    /// Its CRS
    crs: Crs,
    /// Its levels, the coarsest first, and the longitudes and latitudes it covers
    grid: Reprojection,
}

/// A source tile a Mercator tile is made from
#[derive(Clone, Debug, PartialEq)]
pub struct SourceTile {
    /// Its URL
    pub url: String,
    /// Its top-left corner in the source's CRS (x east, y north)
    corner: DVec2,
    /// Its width and height in the source's CRS
    size: DVec2,
}

impl Regrid {
    /// Whether longitude depends on x alone in `source`'s CRS (longitudes and latitudes, a Mercator): a tile there never
    /// goes across ±180°, and an edge half the world long or more is one, not the shorter way round
    fn meridians_are_vertical(&self, source: &SourceTile) -> bool {
        let longitude = |across: f64, down: f64| {
            let offset = DVec2::new(across, -down) * source.size;

            self.crs.inverse(source.corner + offset).x
        };

        [0.0, 1.0]
            .iter()
            .all(|&side| (longitude(side, 0.0) - longitude(side, 1.0)).abs() < 1e-9)
    }

    /// The source of tiles at `tiles` in the grid `set`
    ///
    /// # Errors
    ///
    /// The grid's CRS is not one built into isard
    pub fn new(tiles: &str, set: &TileMatrixSet) -> Result<Self, String> {
        let mut crs = Crs::from_name(&set.crs).ok_or_else(|| {
            format!(
                "isard: vector tiles in the grid of {}: a CRS built into isard only",
                set.crs
            )
        })?;
        let matrices = set.matrices.iter().map(Matrix::from).collect();
        let grid = Reprojection::new(matrices, set.bounds, &mut crs);

        Ok(Self {
            tiles: tiles.to_owned(),
            crs,
            grid,
        })
    }

    /// The tile URL template (`{z}`, `{x}`, `{y}` those of Web Mercator) that names the source of tiles at `tiles` in
    /// the grid `set`
    ///
    /// # Errors
    ///
    /// The grid cannot be written as JSON (a number that is not finite)
    pub fn template(tiles: &str, set: &TileMatrixSet) -> Result<String, String> {
        let described = Described {
            tiles: tiles.to_owned(),
            grid: set.clone(),
        };
        let json = serde_json::to_string(&described)
            .map_err(|e| format!("isard: vector tiles in the grid of {}: {e}", set.crs))?;

        Ok(format!("{SCHEME}{}/{{z}}/{{x}}/{{y}}", component(&json)))
    }

    /// What the URL of a tile of a source in another grid asks: the part of it that names the source (`of_source`,
    /// the same for every tile of the source: what to keep a source read by) and the Mercator tile; none for a URL
    /// that is not such a tile's
    ///
    /// # Errors
    ///
    /// A URL of such a source that `template` did not write
    pub fn asked(url: &str) -> Result<Option<(&str, MercatorTile)>, String> {
        let Some(named) = url.strip_prefix(SCHEME) else {
            return Ok(None);
        };
        let parts: Vec<&str> = named.split('/').collect();
        let &[source, z, x, y] = parts.as_slice() else {
            return Err(unreadable(url));
        };
        let (Ok(z), Ok(x), Ok(y)) = (z.parse(), x.parse(), y.parse()) else {
            return Err(unreadable(url));
        };

        Ok(Some((source, (z, x, y))))
    }

    /// The source a URL names by its part `source` (`asked`): its JSON read and its grid made ready, once for all of
    /// its tiles by whoever keeps it
    ///
    /// # Errors
    ///
    /// Not what `template` wrote, or as `new`
    pub fn of_source(source: &str) -> Result<Self, String> {
        let described: Described = decoded(source)
            .and_then(|json| serde_json::from_str(&json).ok())
            .ok_or_else(|| unreadable(source))?;

        Self::new(&described.tiles, &described.grid)
    }

    /// The source a tile URL template names (`template`); none for the template of tiles in Web Mercator
    ///
    /// # Errors
    ///
    /// As `of_source`
    pub fn of_template(template: &str) -> Result<Option<Self>, String> {
        template
            .strip_prefix(SCHEME)
            .map(|named| Self::of_source(named.split('/').next().unwrap_or_default()))
            .transpose()
    }

    /// The map zooms the source spans: smallest, largest (`Reprojection::zooms`)
    #[must_use]
    pub fn zooms(&mut self) -> (u8, u8) {
        self.grid.zooms(&mut self.crs)
    }

    /// The source tiles Mercator tile `z`/`x`/`y` is made from: those its square and its buffer span at the level
    /// whose tiles are about its size, a coarser level while they would be more than `MAX_SOURCE_TILES`; none where
    /// the source has nothing
    #[must_use]
    pub fn sources(&self, (z, x, y): MercatorTile) -> Vec<SourceTile> {
        if self.grid.outside_bounds((z, x, y)) {
            return Vec::new();
        }

        let tiles = f64::from(1_u32 << z.min(31));
        let lon_lat_at = |u: f64, v: f64| lon_lat(DVec2::new((f64::from(x) + u) / tiles, (f64::from(y) + v) / tiles));

        // The box of the CRS around the tile and its buffer, from points along its edges and inside
        let margin = BUFFER / EXTENT;
        let along = |k: usize| -margin + (1.0 + 2.0 * margin) * k as f64 / (SAMPLES - 1) as f64;
        let mut points: Vec<f64> = (0..SAMPLES * SAMPLES)
            .flat_map(|k| lon_lat_at(along(k % SAMPLES), along(k / SAMPLES)).to_array())
            .collect();

        self.crs.forward_strided(&mut points, 2);

        let Some(spanned) = Bounds::of(&points) else {
            return Vec::new();
        };
        let across = (spanned[2] - spanned[0]).max(spanned[3] - spanned[1]);
        let nearest = self.grid.nearest_level(across, |m| m.resolution * m.tile_width);

        self.grid
            .matrices
            .iter()
            .take(nearest + 1)
            .rev()
            .map(|matrix| (matrix, tiles_in(matrix, spanned)))
            .find(|(_, [c0, r0, c1, r1])| (c1 - c0 + 1.0).max(0.0) * (r1 - r0 + 1.0).max(0.0) <= MAX_SOURCE_TILES)
            .map_or_else(Vec::new, |(matrix, [c0, r0, c1, r1])| {
                let size = DVec2::new(
                    matrix.resolution * matrix.tile_width,
                    matrix.resolution_y * matrix.tile_height,
                );
                let origin = DVec2::from_array(matrix.origin);

                (c0 as i64..=c1 as i64)
                    .flat_map(|col| (r0 as i64..=r1 as i64).map(move |row| (col, row)))
                    .map(|(col, row)| {
                        let corner = origin + DVec2::new(col as f64, -(row as f64)) * size;
                        let bbox = [corner.x, corner.y - size.y, corner.x + size.x, corner.y];
                        let pixels = (matrix.tile_width, matrix.tile_height);

                        SourceTile {
                            url: grid_tile_url(&self.tiles, &matrix.id, (col, row), bbox, pixels),
                            corner,
                            size,
                        }
                    })
                    .collect()
            })
    }

    /// Mercator tile `z`/`x`/`y` made from its source tiles (`sources`) and their bytes (`bodies`, in the same order;
    /// empty for a tile the source does not have): the bytes of a vector tile, empty where nothing of them lies in it
    ///
    /// # Errors
    ///
    /// A source tile is malformed
    #[expect(
        clippy::too_many_lines,
        reason = "a feature's way from its source tile to this one, in order"
    )]
    pub fn tile(
        &self,
        (z, x, y): MercatorTile,
        sources: &[SourceTile],
        bodies: &[impl AsRef<[u8]>],
    ) -> Result<Vec<u8>, mvt::Error> {
        let tiles = f64::from(1_u32 << z.min(31));
        let tile_corner = DVec2::new(f64::from(x), f64::from(y));
        let mut made: Vec<(String, LayerWriter)> = Vec::new();
        // The world across, and its north and south edges, in the units of the tile made
        let world = tiles * EXTENT;
        let (north, south) = (-tile_corner.y * EXTENT, (tiles - tile_corner.y) * EXTENT);
        // Each point of the lists brought within half a world of the one before it, a list's first of the first
        // list's: a line or a ring across ±180° goes on past the world's edge instead of back across it
        let follow_across_180 = |lists: &mut [Vec<DVec2>]| {
            let mut first = lists.first().and_then(|list| list.first()).map_or(0.0, |p| p.x);

            for list in lists {
                let mut last = first;

                for p in list.iter_mut() {
                    p.x -= ((p.x - last) / world).round() * world;
                    last = p.x;
                }
                first = list.first().map_or(first, |p| p.x);
            }
        };
        // Past the edge of the Mercator world on a pole's side, and past the tile's buffer
        let past_the_edge = |north_pole: bool| {
            if north_pole {
                north - 2.0 * BUFFER
            } else {
                south + 2.0 * BUFFER
            }
        };
        let past_the_world = |p: DVec2| p.y < north - BUFFER || p.y > south + BUFFER;
        // A ring round a pole does not come back to its first point but a world away: closed along the edge of the
        // Mercator world on that pole's side, past the tile's buffer; so is one with a corner at the pole, which is at
        // every longitude. Whether there is one of either
        let close_round_the_pole = |rings: &mut [Vec<DVec2>]| {
            let mut closed = false;

            for ring in rings {
                // At the pole (`pole_first`): from its last point's longitude to its first's
                if let &[pole, .., last] = ring.as_slice()
                    && past_the_world(pole)
                {
                    ring.push(DVec2::new(last.x, pole.y));
                    closed = true;
                    continue;
                }

                let (Some(&first), Some(&last)) = (ring.first(), ring.last()) else {
                    continue;
                };
                let round = ((last.x - first.x) / world).round() * world;

                if round == 0.0 {
                    continue;
                }

                let middle = ring.iter().map(|p| p.y).sum::<f64>() / ring.len() as f64;
                let edge = past_the_edge(middle < f64::midpoint(north, south));
                let end = first.x + round;

                ring.extend([
                    DVec2::new(end, first.y),
                    DVec2::new(end, edge),
                    DVec2::new(first.x, edge),
                ]);
                closed = true;
            }

            closed
        };

        for (source, body) in sources.iter().zip(bodies) {
            let straight = self.meridians_are_vertical(source);
            for layer in mvt::decode(body.as_ref(), |_| true)? {
                let extent = f64::from(layer.extent);
                // A point of the source tile (its units) in the units of the tile made; of a ring (`round`), past the
                // world's edge at a pole
                let placed = |p: DVec2, round: bool| {
                    let in_crs = source.corner + DVec2::new(p.x, -p.y) / extent * source.size;
                    let degrees = self.crs.inverse(in_crs);
                    let mut at = (mercator(degrees.x, degrees.y) * tiles - tile_corner) * EXTENT;

                    if round && degrees.y.abs() > POLE {
                        at.y = past_the_edge(degrees.y > 0.0);
                    }

                    at
                };
                let at = made
                    .iter()
                    .position(|(name, _)| *name == layer.name)
                    .unwrap_or_else(|| {
                        made.push((layer.name.clone(), LayerWriter::default()));
                        made.len() - 1
                    });

                for feature in layer.features() {
                    let kind = feature.geometry_type();
                    let source_lists: Vec<Vec<DVec2>> = feature
                        .geometry()
                        .map(|list| {
                            list.iter()
                                .map(|&[px, py]| DVec2::new(f64::from(px), f64::from(py)))
                                .collect()
                        })
                        .collect();
                    // Lists cut to the source tile (`rings`, or not), at their place in the tile made
                    let place = |lists: Vec<Vec<DVec2>>, rings: bool| {
                        let round = rings && !straight;
                        let mut lists: Vec<Vec<DVec2>> = lists
                            .into_iter()
                            .map(|list| list.into_iter().map(|p| placed(p, round)).collect::<Vec<DVec2>>())
                            .filter(|list| list.iter().all(|p| p.is_finite()))
                            .collect();

                        if round {
                            for ring in &mut lists {
                                pole_first(ring, past_the_world);
                            }
                        }

                        if !straight && kind != GeometryType::Point {
                            follow_across_180(&mut lists);
                        }

                        lists
                    };
                    let in_tile_made = |kind: GeometryType, lists: &[Vec<DVec2>]| -> Vec<Vec<[i32; 2]>> {
                        (if straight { &[0.0][..] } else { &[-1.0, 0.0, 1.0] })
                            .iter()
                            .flat_map(|worlds| cut_copy(kind, lists, worlds * world))
                            .map(|list| list.iter().map(|p| p.round().as_ivec2().to_array()).collect())
                            .collect()
                    };
                    let cut_to_source = source_lists
                        .iter()
                        .flat_map(|list| cut(kind, list.clone(), DVec2::ZERO, DVec2::splat(extent)))
                        .collect();
                    let polygon = kind == GeometryType::Polygon;
                    let mut placed_lists = place(cut_to_source, polygon);
                    // Whether its rings have edges that are not its own: along the source tile's, or round a pole
                    let edges_added = polygon
                        && ((!straight && close_round_the_pole(&mut placed_lists))
                            || source_lists.iter().flatten().any(|&p| !within(p, extent)));
                    let lists = in_tile_made(kind, &placed_lists);

                    if lists.is_empty() {
                        continue;
                    }

                    let writer = &mut made[at].1;

                    if edges_added {
                        let outline = source_lists.iter().flat_map(|ring| own_edges(ring, extent)).collect();
                        let outline = in_tile_made(GeometryType::Line, &place(outline, false));

                        writer.polygon(feature.id(), feature.properties(), &lists, &outline);
                    } else {
                        writer.feature(feature.id(), kind, feature.properties(), &lists);
                    }
                }
            }
        }

        let mut tile = Vec::new();

        for (name, layer) in made {
            if !layer.is_empty() {
                layer.finish(&name, EXTENT as u32, &mut tile);
            }
        }

        Ok(tile)
    }
}

/// A ring with a corner at a pole (`at_pole`) begun there, at its next point's longitude: the pole's own would bring the
/// ring near it, and the ring's longitudes go on from one to the next everywhere else
fn pole_first(ring: &mut Vec<DVec2>, at_pole: impl Fn(DVec2) -> bool) {
    let Some(first) = ring.iter().position(|&p| at_pole(p)) else {
        return;
    };
    let y = ring[first].y;

    ring.rotate_left(first);
    ring.retain(|&p| !at_pole(p));
    if let Some(next) = ring.first() {
        ring.insert(0, DVec2::new(next.x, y));
    }
}

/// What a URL of a source in another grid that `Regrid::template` did not write is refused with
fn unreadable(url: &str) -> String {
    format!("isard: {url}: not the URL of a tile of a source in another grid")
}

/// The tiles of `matrix` a box of its CRS spans (first column, first row, last column, last row), within its size and
/// its limits: the last before the first where it spans none
fn tiles_in(matrix: &Matrix, [x0, y0, x1, y1]: [f64; 4]) -> [f64; 4] {
    let (width, height) = (
        matrix.resolution * matrix.tile_width,
        matrix.resolution_y * matrix.tile_height,
    );
    let [ox, oy] = matrix.origin;
    let [c0, r0, c1, r1] = matrix
        .limits
        .unwrap_or([0.0, 0.0, matrix.matrix_width - 1.0, matrix.matrix_height - 1.0]);

    [
        c0.max(((x0 - ox) / width).floor()),
        r0.max(((oy - y1) / height).floor()),
        c1.min(((x1 - ox) / width).floor()),
        r1.min(((oy - y0) / height).floor()),
    ]
}

/// Whether a point is inside a source tile `extent` units across, on none of its sides
fn within(p: DVec2, extent: f64) -> bool {
    p.cmpgt(DVec2::ZERO).all() && p.cmplt(DVec2::splat(extent)).all()
}

/// The edges of a ring inside its source tile (`extent` units across), as lines: those along the tile's sides left out,
/// where a server cut the ring or its polygon goes on in the next tile
#[expect(clippy::float_cmp, reason = "`clip_line` cuts at the side's very coordinate")]
fn own_edges(ring: &[DVec2], extent: f64) -> Vec<Vec<DVec2>> {
    // Begun where the ring is cut, if it is: the edges before and after its first point stay one line
    let first = ring.iter().position(|&p| !within(p, extent)).unwrap_or(0);
    let open = if ring.first() == ring.last() {
        &ring[..ring.len().saturating_sub(1)]
    } else {
        ring
    };
    let closed: Vec<DVec2> = open.iter().cycle().skip(first).take(open.len() + 1).copied().collect();
    let along_a_side = |a: DVec2, b: DVec2| {
        [0.0, extent]
            .into_iter()
            .any(|side| (a.x == side && b.x == side) || (a.y == side && b.y == side))
    };
    let mut lines = Vec::new();

    clip_line(&closed, DVec2::ZERO, DVec2::splat(extent), |run| {
        lines.extend(
            run.chunk_by(|&a, &b| !along_a_side(a, b))
                .filter(|line| line.len() >= 2)
                .map(<[DVec2]>::to_vec),
        );
    });

    lines
}

/// A feature's point `lists` moved `east` (whole worlds) and cut to a tile made and its buffer; those moved that only
/// reach the buffer left out (the whole world's tile would hold its own edges again)
fn cut_copy(kind: GeometryType, lists: &[Vec<DVec2>], east: f64) -> Vec<Vec<DVec2>> {
    let (min, max) = (DVec2::splat(-BUFFER), DVec2::splat(EXTENT + BUFFER));
    let reaches = |list: &&Vec<DVec2>| {
        let (west, last) = list
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| (a.min(p.x), b.max(p.x)));

        east == 0.0 || (west + east < EXTENT && last + east > 0.0)
    };

    lists
        .iter()
        .filter(reaches)
        .flat_map(|list| {
            let moved = list.iter().map(|&p| p + DVec2::new(east, 0.0)).collect();

            cut(kind, moved, min, max)
        })
        .collect()
}

/// A point list of a feature cut to the box from `min` to `max`, by its geometry type: the points inside (the far
/// sides left to the next tile), a line's runs inside, a ring's part inside; nothing for a type not said
fn cut(kind: GeometryType, list: Vec<DVec2>, min: DVec2, max: DVec2) -> Vec<Vec<DVec2>> {
    match kind {
        GeometryType::Unknown => Vec::new(),
        GeometryType::Point => {
            let inside: Vec<DVec2> = list
                .into_iter()
                .filter(|p| p.cmpge(min).all() && p.cmplt(max).all())
                .collect();

            if inside.is_empty() { Vec::new() } else { vec![inside] }
        }
        GeometryType::Line => {
            let mut runs = Vec::new();

            clip_line(&list, min, max, |run| runs.push(run.to_vec()));
            runs
        }
        GeometryType::Polygon => {
            let ring = clip_ring(list, min, max);

            if ring.len() >= 3 { vec![ring] } else { Vec::new() }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::city::RoofMode;
    use crate::maplibre_style::Drawn;
    use crate::maplibre_style::paint::Part;
    use crate::mvt::{TileLayer, Value};
    use crate::vector_tiles::cut::cut_tile;
    use crate::vector_tiles::styles::{Source, StyledFeature, TileAt};
    use crate::xyz::tile_matrix_set::TileMatrix;

    const TILES: &str = "t/{z}/{y}/{x}";
    /// A town's longitude and latitude
    const TOWN: [f64; 2] = [100.0, 40.0];

    /// Tiles in longitudes and latitudes, levels 0 to 5 (`WorldCRS84Quad`: two tiles at level 0), over `bounds`
    fn lon_lat_grid(bounds: Option<[f64; 4]>) -> TileMatrixSet {
        let matrices = (0..=5_u32)
            .map(|level| TileMatrix {
                id: level.to_string(),
                resolution: 180.0 / 256.0 / f64::from(1 << level),
                resolution_y: None,
                origin: [-180.0, 90.0],
                tile_width: 256.0,
                tile_height: 256.0,
                matrix_width: Some(f64::from(2 << level)),
                matrix_height: Some(f64::from(1 << level)),
                limits: None,
            })
            .collect();

        TileMatrixSet {
            crs: "EPSG:4326".to_owned(),
            matrices,
            bounds,
            name: None,
        }
    }

    /// The level, row and column of a source tile, from its URL (`TILES`)
    fn level_row_col(url: &str) -> [f64; 3] {
        let numbers: Vec<f64> = url.split('/').skip(1).map(|n| n.parse().unwrap()).collect();

        [numbers[0], numbers[1], numbers[2]]
    }

    /// A source tile: a polygon over all of it, a line across it along its middle and past its edges, the town where
    /// it lies in it
    fn source_tile(url: &str) -> Vec<u8> {
        let [level, row, col] = level_row_col(url);
        let span = 180.0 / 2_f64.powf(level);
        let town = DVec2::new((TOWN[0] + 180.0) / span - col, (90.0 - TOWN[1]) / span - row) * EXTENT;
        let kind = |kind: &'static str| [("kind", Value::String(kind))].into_iter();
        let mut layer = LayerWriter::default();
        let square = vec![[0, 0], [4096, 0], [4096, 4096], [0, 4096]];

        layer.feature(None, GeometryType::Polygon, kind("land"), &[square]);
        layer.feature(
            None,
            GeometryType::Line,
            kind("road"),
            &[vec![[-64, 2048], [4160, 2048]]],
        );
        if town.cmpge(DVec2::ZERO).all() && town.cmplt(DVec2::splat(EXTENT)).all() {
            layer.feature(
                Some(9),
                GeometryType::Point,
                kind("town"),
                &[vec![town.as_ivec2().to_array()]],
            );
        }

        let mut tile = Vec::new();

        layer.finish("l", 4096, &mut tile);
        tile
    }

    /// One tile over the Arctic in EPSG:3413, 2^23 m across, its points in metres from its corner
    const ARCTIC: f64 = 8_388_608.0;

    /// The Arctic in EPSG:3413 in `across` × `across` tiles
    fn arctic(across: f64) -> Regrid {
        let half = ARCTIC / 2.0;
        let set = TileMatrixSet {
            crs: "EPSG:3413".to_owned(),
            matrices: vec![TileMatrix {
                id: "0".to_owned(),
                resolution: ARCTIC / across / 256.0,
                resolution_y: None,
                origin: [-half, half],
                tile_width: 256.0,
                tile_height: 256.0,
                matrix_width: Some(across),
                matrix_height: Some(across),
                limits: None,
            }],
            bounds: None,
            name: None,
        };

        Regrid::new(TILES, &set).expect("a grid")
    }

    /// The rings of a vector tile's features
    fn rings_of(tile: &[u8]) -> Vec<Vec<[i32; 2]>> {
        mvt::decode(tile, |_| true)
            .expect("a tile written")
            .iter()
            .flat_map(TileLayer::features)
            .flat_map(|feature| feature.geometry().map(<[[i32; 2]]>::to_vec).collect::<Vec<_>>())
            .collect()
    }

    /// The rings of Mercator tile `tile` made from one ring in EPSG:3413 (metres)
    fn arctic_rings(ring: &[[f64; 2]], tile: MercatorTile) -> Vec<Vec<[i32; 2]>> {
        let half = ARCTIC / 2.0;
        let regrid = arctic(1.0);
        let ring = ring
            .iter()
            .map(|&[x, y]| [(x + half).round() as i32, (half - y).round() as i32])
            .collect();
        let none = std::iter::empty::<(&str, Value)>();
        let mut layer = LayerWriter::default();
        let mut body = Vec::new();

        layer.feature(None, GeometryType::Polygon, none, &[ring]);
        layer.finish("l", ARCTIC as u32, &mut body);

        let sources = regrid.sources(tile);

        assert_eq!(sources.len(), 1);

        rings_of(&regrid.tile(tile, &sources, &[body]).expect("a tile"))
    }

    #[test]
    fn a_ring_s_own_edges_are_those_inside_its_tile_not_those_it_was_cut_along() {
        let ring = |points: &[[f64; 2]]| points.iter().copied().map(DVec2::from).collect::<Vec<_>>();

        // Over the whole tile: none of its edges are its own
        assert_eq!(
            own_edges(
                &ring(&[[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0], [0.0, 0.0]]),
                100.0
            ),
            Vec::<Vec<DVec2>>::new()
        );
        // Cut along the west side by its server: one line, from that side back to it
        assert_eq!(
            own_edges(
                &ring(&[[50.0, 20.0], [50.0, 60.0], [0.0, 60.0], [0.0, 20.0], [50.0, 20.0]]),
                100.0
            ),
            [ring(&[[0.0, 20.0], [50.0, 20.0], [50.0, 60.0], [0.0, 60.0]])]
        );
        // Going past the west side, in the source's buffer: the same line
        assert_eq!(
            own_edges(
                &ring(&[[50.0, 20.0], [50.0, 60.0], [-50.0, 60.0], [-50.0, 20.0], [50.0, 20.0]]),
                100.0
            ),
            [ring(&[[0.0, 20.0], [50.0, 20.0], [50.0, 60.0], [0.0, 60.0]])]
        );
    }

    /// The x of the ends of the lines outlining the land of Mercator tile `tile`, cut as they are drawn
    fn outlines_drawn(bytes: &[u8], (z, x, y): MercatorTile) -> Vec<f64> {
        let layers = mvt::decode(bytes, |_| true).unwrap();
        let features: Vec<StyledFeature> = (0..layers[0].len())
            .filter(|&k| layers[0].feature(k).unwrap().property("kind") == Some(Value::String("land")))
            .flat_map(|k| {
                [(Drawn::Fill, Part::Outline), (Drawn::Line, Part::Body)].map(|(drawn, part)| StyledFeature {
                    sublayer: 0,
                    source: Source::Feature {
                        layer: 0,
                        feature: k as u32,
                    },
                    drawn,
                    part,
                })
            })
            .collect();
        let at = TileAt {
            z,
            x,
            y,
            source_max_zoom: 14,
            deepest: 18,
            covered: &[],
        };

        assert_ne!(features.len(), 0);

        cut_tile(&features, &layers, &at, RoofMode::Data, 1).lines.points
    }

    #[test]
    fn the_edges_of_the_source_tiles_are_not_outlined() {
        // Land over the whole of every source tile, none of its edges a coast
        let grid = lon_lat_grid(None);
        let tile = (4, 12, 6);

        assert_eq!(outlines_drawn(&made_bytes(&grid, tile).0, tile), Vec::<f64>::new());
    }

    /// The lowest and highest x and y of `rings`
    fn bounds_of(rings: &[Vec<[i32; 2]>]) -> [i32; 4] {
        rings
            .iter()
            .flatten()
            .fold([i32::MAX, i32::MAX, i32::MIN, i32::MIN], |[a, b, c, d], &[x, y]| {
                [a.min(x), b.min(y), c.max(x), d.max(y)]
            })
    }

    #[test]
    fn a_polygon_across_180_degrees_is_not_stretched_round_the_world() {
        // 179° E to 179° W, 74° to 76° N, projected by PROJ (cct +proj=stere +lat_0=90 +lat_ts=70 +lon_0=-45)
        let ring = [
            [-1_211_577.159, 1_254_624.876],
            [-1_254_624.876, 1_211_577.159],
            [-1_096_179.200, 1_058_567.949],
            [-1_058_567.949, 1_096_179.200],
        ];
        // A degree is 4096/45 = 91 units of a level 3 tile
        let [west, _, east, _] = bounds_of(&arctic_rings(&ring, (3, 7, 1)));

        assert_eq!([west, east], [4005, 4187]);

        let [west, _, east, _] = bounds_of(&arctic_rings(&ring, (3, 0, 1)));

        assert_eq!([west, east], [-91, 91]);
        // Nor drawn on the other side of the world
        assert_eq!(arctic_rings(&ring, (3, 3, 1)), Vec::<Vec<[i32; 2]>>::new());
    }

    #[test]
    fn a_polygon_round_the_pole_covers_it() {
        // 80° N at longitudes 0°, 90°, 180° and -90°, projected by PROJ
        let side = 767_861.606;
        let ring = [[side, -side], [side, side], [-side, side], [-side, -side]];
        let [west, north, east, south] = bounds_of(&arctic_rings(&ring, (0, 0, 0)));

        // The whole width with the buffer, from the top of the world down to 80° N: (0.5 - ln(tan 85°) / 2π) · 4096
        assert_eq!([west, north, east], [-128, -128, 4224]);
        assert!((459..=461).contains(&south), "{south}");
    }

    /// Whether a point is inside a ring (the ray towards the east crosses it an odd number of times)
    fn is_inside(ring: &[[i32; 2]], x: f64, y: f64) -> bool {
        let next = ring.iter().cycle().skip(1);

        ring.iter()
            .zip(next)
            .map(|(a, b)| (a.map(f64::from), b.map(f64::from)))
            .filter(|(a, b)| (a[1] > y) != (b[1] > y) && x < a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]))
            .count()
            % 2
            == 1
    }

    #[test]
    fn each_of_four_tiles_with_their_corner_at_the_pole_covers_its_quarter_up_to_it() {
        let regrid = arctic(2.0);
        let world = (0, 0, 0);
        let sources = regrid.sources(world);
        let none = std::iter::empty::<(&str, Value)>();
        let mut layer = LayerWriter::default();
        let mut body = Vec::new();

        // Sea over the whole of each
        layer.feature(
            None,
            GeometryType::Polygon,
            none,
            &[vec![[0, 0], [4096, 0], [4096, 4096], [0, 4096]]],
        );
        layer.finish("l", 4096, &mut body);
        assert_eq!(sources.len(), 4);

        // The longitudes in the middle of the tiles, column after column from the north: 135° is up, 45° right
        let middles = [180.0, -90.0, 90.0, 0.0];

        for alone in 0..4 {
            let bodies: Vec<&[u8]> = (0..4).map(|k| if k == alone { &body[..] } else { &[] }).collect();
            let rings = rings_of(&regrid.tile(world, &sources, &bodies).expect("a tile"));

            // At the top of the world, and at 80° N; 40° on either side of the middle, in a quarter 90° wide
            for (k, middle) in middles.iter().enumerate() {
                for (away, y) in [(-40.0, 0.5), (0.0, 0.5), (40.0, 0.5), (-40.0, 460.5), (40.0, 460.5)] {
                    let x = (middle + away + 180.0_f64).rem_euclid(360.0) / 360.0 * EXTENT;
                    let covered = rings.iter().any(|ring| is_inside(ring, x + 0.5, y));

                    assert_eq!(covered, k == alone, "tile {alone}: {middle} {away} {y}");
                }
            }
        }
    }

    #[test]
    fn a_polygon_of_three_quarters_with_its_corner_at_the_pole_leaves_the_fourth() {
        // From the pole towards 0°, 90°, 180° and -90°, at 80° N as projected by PROJ, back to the pole
        let side = 767_861.606;
        let rings = arctic_rings(
            &[[0.0, 0.0], [side, -side], [side, side], [-side, side], [-side, -side]],
            (0, 0, 0),
        );
        let covered = |lon: f64| {
            let x = (lon + 180.0) / 360.0 * 4096.0;

            rings.iter().any(|ring| is_inside(ring, x, 200.5))
        };

        assert_eq!([45.0, 135.0, -135.0].map(covered), [true; 3]);
        assert_eq!([-80.0, -45.0, -10.0].map(covered), [false; 3]);
    }

    /// The URL of Mercator tile `tile` of the source in `grid`
    fn url_of(grid: &TileMatrixSet, (z, x, y): MercatorTile) -> String {
        Regrid::template(TILES, grid)
            .unwrap()
            .replace("{z}", &z.to_string())
            .replace("{x}", &x.to_string())
            .replace("{y}", &y.to_string())
    }

    /// Mercator tile `tile` of the source in `grid`, read back: its layers and the source tiles it was made from
    fn made(grid: &TileMatrixSet, tile: MercatorTile) -> (Vec<mvt::TileLayer>, Vec<String>) {
        let (bytes, asked) = made_bytes(grid, tile);

        (mvt::decode(&bytes, |_| true).unwrap(), asked)
    }

    /// The bytes of Mercator tile `tile` of the source in `grid`, and the source tiles it was made from
    fn made_bytes(grid: &TileMatrixSet, tile: MercatorTile) -> (Vec<u8>, Vec<String>) {
        let url = url_of(grid, tile);
        let (source, asked) = Regrid::asked(&url).unwrap().unwrap();
        let regrid = Regrid::of_source(source).unwrap();
        let sources = regrid.sources(asked);
        let bodies: Vec<Vec<u8>> = sources.iter().map(|source| source_tile(&source.url)).collect();
        let bytes = regrid.tile(asked, &sources, &bodies).unwrap();

        assert_eq!(asked, tile);

        (bytes, sources.into_iter().map(|source| source.url).collect())
    }

    /// The x of every point of the features of `layer` whose `kind` is `kind`
    fn xs_of(layer: &mvt::TileLayer, kind: &str) -> Vec<i32> {
        layer
            .features()
            .filter(|f| f.property("kind") == Some(Value::String(kind)))
            .flat_map(|f| f.geometry().flatten().map(|p| p[0]).collect::<Vec<_>>())
            .collect()
    }

    #[test]
    fn another_url_is_not_one() {
        assert!(Regrid::asked("https://example.org/1/2/3.pbf").unwrap().is_none());
        assert!(
            Regrid::of_template("https://example.org/{z}/{x}/{y}.pbf")
                .unwrap()
                .is_none()
        );
        assert!(Regrid::of_source("%7B%7D").is_err());
        assert!(Regrid::asked("regrid:x/1/2").is_err());
    }

    #[test]
    fn every_tile_of_a_source_names_it_by_the_same_part_of_its_url() {
        let grid = lon_lat_grid(None);
        let template = Regrid::template(TILES, &grid).unwrap();
        let urls = [url_of(&grid, (4, 12, 6)), url_of(&grid, (2, 3, 1))];
        let (first, _) = Regrid::asked(&urls[0]).unwrap().unwrap();
        let (second, tile) = Regrid::asked(&urls[1]).unwrap().unwrap();

        assert_eq!((first, tile), (second, (2, 3, 1)));
        assert!(Regrid::of_template(&template).unwrap().is_some());
        assert_eq!(Regrid::of_source(first).unwrap().sources(tile).len(), 4);
    }

    #[test]
    fn a_grid_in_a_crs_not_built_in_is_refused() {
        let grid = TileMatrixSet {
            crs: "EPSG:99999".to_owned(),
            ..lon_lat_grid(None)
        };

        assert!(Regrid::new(TILES, &grid).unwrap_err().contains("EPSG:99999"));
    }

    #[test]
    fn a_mercator_tile_from_the_source_tiles_of_about_its_size_each_point_where_it_lies() {
        // The tile of level 4 the town lies in: 12/6, 90° to 112.5° east, 21.9° to 41° north
        let in_mercator = mercator(TOWN[0], TOWN[1]) * 16.0;
        let (layers, asked) = made(&lon_lat_grid(None), (4, 12, 6));
        let layer = &layers[0];

        assert_eq!(in_mercator.floor(), DVec2::new(12.0, 6.0));
        // Source level 3 or 4, a few tiles
        assert!((1..=16).contains(&asked.len()), "{asked:?}");
        assert!(
            asked.iter().all(|url| [3.0, 4.0].contains(&level_row_col(url)[0])),
            "{asked:?}"
        );
        assert_eq!((layers.len(), layer.name.as_str(), layer.extent), (1, "l", 4096));

        // The town once, where it lies, its id kept
        let towns: Vec<_> = layer
            .features()
            .filter(|f| f.property("kind") == Some(Value::String("town")))
            .collect();
        let [qx, qy] = towns[0].geometry().next().unwrap()[0];
        let expected = in_mercator.fract() * EXTENT;

        assert_eq!((towns.len(), towns[0].id()), (1, Some(9)));
        assert!((f64::from(qx) - expected.x).abs() < 2.0 && (f64::from(qy) - expected.y).abs() < 2.0);

        // The land covers the tile and its buffer, cut from each source tile
        let land = xs_of(layer, "land");

        assert_eq!(
            (land.iter().min(), land.iter().max()),
            (Some(&-128), Some(&(4096 + 128)))
        );
    }

    #[test]
    fn lines_cut_to_their_source_tile_then_to_the_mercator_tile_and_its_buffer() {
        let (layers, _) = made(&lon_lat_grid(None), (2, 3, 1));
        let roads = xs_of(&layers[0], "road");

        assert_ne!(roads, Vec::<i32>::new());
        assert!(roads.iter().all(|x| (-128..=4096 + 128).contains(x)), "{roads:?}");
    }

    #[test]
    fn nothing_outside_the_bounds_of_the_grid() {
        let (layers, asked) = made(&lon_lat_grid(Some([0.0, 0.0, 10.0, 10.0])), (3, 0, 0));

        assert!(layers.is_empty() && asked.is_empty());
    }

    #[test]
    fn the_map_zooms_of_a_source_are_those_its_levels_span() {
        let (min, max) = Regrid::new(TILES, &lon_lat_grid(None)).unwrap().zooms();

        assert!(min < max && max >= 5, "{min} to {max}");
    }
}
