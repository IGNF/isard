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
use crate::mvt::{self, GeometryType, RingKind, RingTurns};
use crate::tile_template::grid_tile_url;
use crate::xyz::reprojection::{Bounds, Matrix, Reprojection};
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
/// Tile units kept past each edge of a tile made: the sides that clipping gives a polygon fall there, where the tile's
/// own cut (`geometry::cut_tile`) drops them instead of drawing them as its outline
const BUFFER: f64 = 128.0;
/// Source tiles one tile is made from at most: a coarser level beyond
const MAX_SOURCE_TILES: f64 = 16.0;
/// The latitude past which a point is at a pole (degrees): a tenth of a millimetre from it, over the rounding of a
/// projection
const POLE: f64 = 90.0 - 1e-9;
/// How far from its straight segment a side may bend before a point is added to it (units of the tile made): what
/// rounding to whole units leaves
const BEND: f64 = 0.5;
/// A segment shorter than this bends by less than `BEND` where the curve's radius is over 64 units (its sagitta is
/// STRAIGHT² / 8 radius), so everywhere but beside a pole (units of the tile made)
const STRAIGHT: f64 = 16.0;
/// A segment shorter than this that bends one way then the other (an S) parts from its straight line by less than `BEND`
/// where the curve's radius at its ends is over 525 units (it parts by `S_SHAPED`² / 62 radius). A great circle's is 652
/// units at least in the tile of the whole world (`EXTENT` / 2π), and doubles at each level
const S_SHAPED: f64 = 128.0;
/// Times a segment is halved at most to follow its bend (32 parts)
const MAX_HALVINGS: u32 = 5;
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
pub struct GridTile {
    /// Its URL
    pub url: String,
    /// Its top-left corner in the source's CRS (x east, y north)
    corner: DVec2,
    /// Its width and height in the source's CRS
    size: DVec2,
}

impl Regrid {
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
    /// the source has nothing, or where even its coarsest level would take more
    #[must_use]
    pub fn sources(&self, (z, x, y): MercatorTile) -> Vec<GridTile> {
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

                        GridTile {
                            url: grid_tile_url(&self.tiles, &matrix.id, (col, row), bbox, pixels),
                            corner,
                            size,
                        }
                    })
                    .collect()
            })
    }

    /// Whether longitude depends on x alone in `source`'s CRS (longitudes and latitudes, a Mercator): a tile there never
    /// goes across ±180°, and an edge half the world long or more is one, not the shorter way round
    fn meridians_are_vertical(&self, source: &GridTile) -> bool {
        let longitude = |across: f64, down: f64| {
            let offset = DVec2::new(across, -down) * source.size;

            self.crs.inverse(source.corner + offset).x
        };

        [0.0, 1.0]
            .iter()
            .all(|&side| (longitude(side, 0.0) - longitude(side, 1.0)).abs() < 1e-9)
    }

    /// Mercator tile `z`/`x`/`y` made from its source tiles (`sources`) and their bytes (`bodies`, in the same order;
    /// empty for a tile the source does not have): the bytes of a vector tile, empty where nothing of them lies in it
    ///
    /// # Errors
    ///
    /// A source tile is malformed
    pub fn tile(
        &self,
        (z, x, y): MercatorTile,
        sources: &[GridTile],
        bodies: &[impl AsRef<[u8]>],
    ) -> Result<Vec<u8>, mvt::Error> {
        let tile_made = TileMade::new((z, x, y));
        let mut made: Vec<(String, LayerWriter)> = Vec::new();

        for (source, body) in sources.iter().zip(bodies) {
            let straight = self.meridians_are_vertical(source);

            for layer in mvt::decode(body.as_ref(), |_| true)? {
                let placing = Placing {
                    crs: &self.crs,
                    source,
                    extent: f64::from(layer.extent),
                    straight,
                    tile_made,
                };
                let at = made
                    .iter()
                    .position(|(name, _)| *name == layer.name)
                    .unwrap_or_else(|| {
                        made.push((layer.name.clone(), LayerWriter::default()));
                        made.len() - 1
                    });

                for feature in layer.features() {
                    placing.write(&feature, &mut made[at].1);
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

/// How the features of a source tile's layer go into the tile being made
struct Placing<'a> {
    /// The source's CRS
    crs: &'a Crs,
    source: &'a GridTile,
    /// Units across the source tile
    extent: f64,
    /// Whether meridians are vertical there (`Regrid::meridians_are_vertical`)
    straight: bool,
    tile_made: TileMade,
}

impl Placing<'_> {
    /// Writes `feature` as it lies in the tile made, nothing where none of it does
    fn write(&self, feature: &mvt::TileFeature, writer: &mut LayerWriter) {
        let kind = feature.geometry_type();
        let source_lists: Vec<Vec<DVec2>> = feature
            .geometry()
            .map(|list| {
                list.iter()
                    .map(|&[x, y]| DVec2::new(f64::from(x), f64::from(y)))
                    .collect()
            })
            .collect();
        let cut_to_source: Vec<Vec<DVec2>> = source_lists
            .iter()
            .flat_map(|list| cut(kind, list.clone(), DVec2::ZERO, DVec2::splat(self.extent)))
            .collect();
        let (mut placed, crosses_180) = self.place(&cut_to_source, kind);
        // Whether its rings have edges that are not its own: along the source tile's, or round a pole
        let edges_added = kind == GeometryType::Polygon
            && ((!self.straight && self.tile_made.close_round_the_pole(&mut placed))
                || source_lists.iter().flatten().any(|&p| !within(p, self.extent)));

        if crosses_180 && kind == GeometryType::Polygon {
            placed = self.tile_made.holes_in_their_outline(placed);
        }

        let lists = self.cut_to_tile_made(kind, &placed);

        if lists.is_empty() {
            return;
        }
        if edges_added {
            let outline: Vec<Vec<DVec2>> = source_lists
                .iter()
                .flat_map(|ring| own_edges(ring, self.extent))
                .collect();
            let (outline, _) = self.place(&outline, GeometryType::Line);
            let outline = self.cut_to_tile_made(GeometryType::Line, &outline);

            writer.polygon(feature.id(), feature.properties(), &lists, &outline);
        } else {
            writer.feature(feature.id(), kind, feature.properties(), &lists);
        }
    }

    /// Lists of points of the source tile (its units), cut to it, at their place in the tile made (its units); a list
    /// with a point out of the CRS's reach left out. And whether they cross ±180°
    fn place(&self, lists: &[Vec<DVec2>], kind: GeometryType) -> (Vec<Vec<DVec2>>, bool) {
        // Where meridians are vertical no ring goes round a pole, nor crosses ±180°
        let of_rings = kind == GeometryType::Polygon && !self.straight;
        let has_sides = kind != GeometryType::Point;
        let mut lists: Vec<Vec<DVec2>> = lists
            .iter()
            .map(|list| {
                if has_sides {
                    self.bent(list, kind == GeometryType::Polygon, of_rings)
                } else {
                    list.iter().map(|&p| self.place_point(p, false)).collect()
                }
            })
            .filter(|list| list.iter().all(|p| p.is_finite()))
            .collect();

        if of_rings {
            for ring in &mut lists {
                self.tile_made.start_at_the_pole(ring);
            }
        }

        let crosses_180 = !self.straight && has_sides && self.tile_made.follow_across_180(&mut lists);

        (lists, crosses_180)
    }

    /// A point of the source tile in the tile made; one of a ring round a pole (`of_ring`) at that pole
    fn place_point(&self, p: DVec2, of_ring: bool) -> DVec2 {
        let in_crs = self.source.corner + DVec2::new(p.x, -p.y) / self.extent * self.source.size;
        let degrees = self.crs.inverse(in_crs);

        if of_ring && degrees.y.abs() > POLE {
            self.tile_made.pole(degrees)
        } else {
            self.tile_made.place(degrees)
        }
    }

    /// The points of a list in the tile made, with points added where a segment, straight in the source's CRS, bends in
    /// Web Mercator (`closed`: the one from the last point to the first too). Left as one segment, a long side would
    /// part from the same side of the next tile, which has other points along it
    fn bent(&self, list: &[DVec2], closed: bool, of_ring: bool) -> Vec<DVec2> {
        let mut out = Vec::with_capacity(list.len());
        let Some(&first) = list.first() else {
            return out;
        };
        let first_placed = self.place_point(first, of_ring);
        let mut placed = first_placed;

        for (i, &from) in list.iter().enumerate() {
            out.push(placed);

            let (to, end) = match list.get(i + 1) {
                Some(&next) => (next, self.place_point(next, of_ring)),
                None if closed => (first, first_placed),
                None => break,
            };

            self.add_bend([from, to], [placed, end], of_ring, MAX_HALVINGS, &mut out);
            placed = end;
        }

        out
    }

    /// Adds to `out` the points between `from` and `to` (of the source tile, at `start` and `end` in the tile made):
    /// the middle where it, or the first quarter, lies more than `BEND` from the straight segment, then those of each
    /// half
    fn add_bend(
        &self,
        [from, to]: [DVec2; 2],
        [start, end]: [DVec2; 2],
        of_ring: bool,
        halvings: u32,
        out: &mut Vec<DVec2>,
    ) {
        if halvings == 0 || start.distance_squared(end) < STRAIGHT * STRAIGHT {
            return;
        }

        let middle = from.midpoint(to);
        let placed = self.place_point(middle, of_ring);
        // A side that bends one way then the other can have its middle on the straight segment, but not its quarter too
        let is_bent = distance_to_segment(placed, start, end) > BEND
            || (start.distance_squared(end) >= S_SHAPED * S_SHAPED
                && distance_to_segment(self.place_point(from.midpoint(middle), of_ring), start, end) > BEND);

        if !is_bent {
            return;
        }
        self.add_bend([from, middle], [start, placed], of_ring, halvings - 1, out);
        out.push(placed);
        self.add_bend([middle, to], [placed, end], of_ring, halvings - 1, out);
    }

    /// Lists at their place cut to the tile made and its buffer, in whole units; those that crossed ±180° also a world
    /// to the west and to the east
    fn cut_to_tile_made(&self, kind: GeometryType, lists: &[Vec<DVec2>]) -> Vec<Vec<[i32; 2]>> {
        let worlds: &[f64] = if self.straight { &[0.0] } else { &[-1.0, 0.0, 1.0] };

        worlds
            .iter()
            .flat_map(|world| cut_copy(kind, lists, world * self.tile_made.world))
            .map(|list| list.iter().map(|p| p.round().as_ivec2().to_array()).collect())
            .collect()
    }
}

/// The Mercator tile being made: where points fall in it, in its own units (`EXTENT` across, y down), and what becomes
/// there of the lines that cross ±180° and of the rings that go round a pole
#[derive(Clone, Copy)]
struct TileMade {
    /// The tiles across the world at its level
    tiles: f64,
    /// Its column and row
    corner: DVec2,
    /// The world across
    world: f64,
    /// The world's north and south edges
    edges: [f64; 2],
}

impl TileMade {
    fn new((z, x, y): MercatorTile) -> Self {
        let tiles = f64::from(1_u32 << z.min(31));
        let corner = DVec2::new(f64::from(x), f64::from(y));

        Self {
            tiles,
            corner,
            world: tiles * EXTENT,
            edges: [-corner.y * EXTENT, (tiles - corner.y) * EXTENT],
        }
    }

    /// Where a longitude and latitude (degrees) fall; on the world's edge past Web Mercator's highest latitude
    fn place(&self, degrees: DVec2) -> DVec2 {
        (mercator(degrees.x, degrees.y) * self.tiles - self.corner) * EXTENT
    }

    /// Where the rings that reach a pole are closed (y): beyond the world's edge on its side, farther than the tile's
    /// buffer shows
    fn beyond_the_edge(&self, north: bool) -> f64 {
        if north {
            self.edges[0] - 2.0 * BUFFER
        } else {
            self.edges[1] + 2.0 * BUFFER
        }
    }

    /// Where a corner of a ring at a pole falls (`degrees`: a latitude past `POLE`)
    fn pole(&self, degrees: DVec2) -> DVec2 {
        DVec2::new(self.place(degrees).x, self.beyond_the_edge(degrees.y > 0.0))
    }

    /// Whether a ring's point is one `pole` gave: only it puts points that far, `mercator` keeping the latitudes past
    /// Web Mercator's limit (85.05°; 88° north, for instance) on the world's edge
    fn is_pole(&self, p: DVec2) -> bool {
        p.y < self.edges[0] - BUFFER || p.y > self.edges[1] + BUFFER
    }

    /// Makes the ring's corner at a pole, if it has one, its first point, at the longitude of the corner after it. A
    /// pole is at every longitude, and the projection gives it any one: `follow_across_180`, which goes from each point
    /// to the next, would take the ring there
    fn start_at_the_pole(&self, ring: &mut Vec<DVec2>) {
        let Some(at) = ring.iter().position(|&p| self.is_pole(p)) else {
            return;
        };
        let y = ring[at].y;

        ring.rotate_left(at);
        // Given twice where the ring closes on it
        ring.retain(|&p| !self.is_pole(p));
        if let Some(next) = ring.first() {
            ring.insert(0, DVec2::new(next.x, y));
        }
    }

    /// Brings each point of the lists within half a world of the one before it, a list's first point of the first
    /// list's: a line or a ring across ±180° goes on past the world's edge instead of back across the whole world.
    /// Whether a point was moved
    fn follow_across_180(&self, lists: &mut [Vec<DVec2>]) -> bool {
        let mut first = lists.first().and_then(|list| list.first()).map_or(0.0, |p| p.x);
        let mut moved = false;

        for list in lists {
            let mut last = first;

            for p in list.iter_mut() {
                let worlds = ((p.x - last) / self.world).round();

                p.x -= worlds * self.world;
                last = p.x;
                moved |= worlds != 0.0;
            }
            first = list.first().map_or(first, |p| p.x);
        }

        moved
    }

    /// Closes the rings that go round a pole, or have a corner there (`start_at_the_pole`), beyond the world's edge on
    /// that pole's side: followed across ±180°, a ring round a pole ends a world away from where it started. Whether
    /// there is such a ring
    fn close_round_the_pole(&self, rings: &mut [Vec<DVec2>]) -> bool {
        let [north, south] = self.edges;
        let mut closed = false;

        for ring in rings {
            let &[first, .., last] = ring.as_slice() else {
                continue;
            };

            if self.is_pole(first) {
                // From the pole at the last corner's longitude to the pole at the second's
                ring.push(DVec2::new(last.x, first.y));
                closed = true;
                continue;
            }

            let worlds_round = ((last.x - first.x) / self.world).round() * self.world;

            if worlds_round == 0.0 {
                continue;
            }

            // The pole on the side of the ring's middle
            let middle = ring.iter().map(|p| p.y).sum::<f64>() / ring.len() as f64;
            let edge = self.beyond_the_edge(middle < f64::midpoint(north, south));
            let end = first.x + worlds_round;

            ring.extend([
                DVec2::new(end, first.y),
                DVec2::new(end, edge),
                DVec2::new(first.x, edge),
            ]);
            closed = true;
        }

        closed
    }

    /// The rings of a polygon feature across ±180°, its holes brought into their outline: `follow_across_180` begins a
    /// hole within half a world of the outline's first point, on either side of it, when an outline most of the way
    /// round a pole goes a whole world to one side. A hole past an end of its outline is cut there, its other part a
    /// world away, at the other end
    fn holes_in_their_outline(&self, rings: Vec<Vec<DVec2>>) -> Vec<Vec<DVec2>> {
        let mut turns = RingTurns::default();
        let (mut west, mut east) = (0.0, 0.0);
        let mut placed = Vec::with_capacity(rings.len());

        for ring in rings {
            let (ring_west, ring_east) = west_and_east(&ring);
            let kind = turns.kind(twice_area(&ring));

            if kind == Some(RingKind::Outline) {
                (west, east) = (ring_west, ring_east);
            }
            if kind != Some(RingKind::Hole) || (ring_west >= west && ring_east <= east) {
                placed.push(ring);
                continue;
            }

            // The moves by whole worlds that bring a part of it between the outline's ends
            let first = ((west - ring_east) / self.world).ceil() as i32;
            let last = ((east - ring_west) / self.world).floor() as i32;

            for world in first..=last {
                let moved = DVec2::new(f64::from(world) * self.world, 0.0);
                let (min, max) = (DVec2::new(west, f64::NEG_INFINITY), DVec2::new(east, f64::INFINITY));

                placed.extend(cut(
                    GeometryType::Polygon,
                    ring.iter().map(|&p| p + moved).collect(),
                    min,
                    max,
                ));
            }
        }

        placed
    }
}

/// The least and the largest x of a list of points
fn west_and_east(list: &[DVec2]) -> (f64, f64) {
    list.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(west, east), p| {
        (west.min(p.x), east.max(p.x))
    })
}

/// Twice a ring's signed area: positive when it turns clockwise on screen (y down). From its first point: far from the
/// tile made, the products of the coordinates themselves would lose a small ring's area in their rounding
fn twice_area(ring: &[DVec2]) -> f64 {
    ring.windows(2)
        .map(|side| (side[0] - ring[0]).perp_dot(side[1] - ring[0]))
        .sum()
}

/// How far a point is from the segment from `start` to `end`
fn distance_to_segment(p: DVec2, start: DVec2, end: DVec2) -> f64 {
    let along = end - start;
    let share = ((p - start).dot(along) / along.length_squared().max(f64::MIN_POSITIVE)).clamp(0.0, 1.0);

    p.distance(start + along * share)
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
        let (list_west, list_east) = west_and_east(list);

        east == 0.0 || (list_west + east < EXTENT && list_east + east > 0.0)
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
    use crate::vector_tiles::geometry::cut_tile;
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

    /// Longitude and latitude in the units of the world's tile
    fn mercator_units(degrees: DVec2) -> DVec2 {
        mercator(degrees.x, degrees.y) * EXTENT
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
        arctic_polygon(&[ring.to_vec()], tile)
    }

    /// The rings of Mercator tile `tile` made from a polygon in EPSG:3413 (metres)
    fn arctic_polygon(rings: &[Vec<[f64; 2]>], tile: MercatorTile) -> Vec<Vec<[i32; 2]>> {
        let half = ARCTIC / 2.0;
        let regrid = arctic(1.0);
        let rings: Vec<Vec<[i32; 2]>> = rings
            .iter()
            .map(|ring| {
                ring.iter()
                    .map(|&[x, y]| [(x + half).round() as i32, (half - y).round() as i32])
                    .collect()
            })
            .collect();
        let none = std::iter::empty::<(&str, Value)>();
        let mut layer = LayerWriter::default();
        let mut body = Vec::new();

        layer.feature(None, GeometryType::Polygon, none, &rings);
        layer.finish("l", ARCTIC as u32, &mut body);

        let sources = regrid.sources(tile);

        assert_eq!(sources.len(), 1);

        rings_of(&regrid.tile(tile, &sources, &[body]).expect("a tile"))
    }

    #[test]
    fn a_long_side_bends_as_in_the_source_s_crs() {
        // The square of 3 000 km a side round the pole, less its quarter to the east: its sides run far from the pole
        let side = 1_500_000.0;
        let square = [[-side, 1e6], [side, 1e6], [side, 2.5e6], [-side, 2.5e6]];
        let tile = (0, 0, 0);
        let crs = Crs::from_name("EPSG:3413").expect("a CRS built in");
        let sides: Vec<[DVec2; 2]> = arctic_rings(&square, tile)
            .iter()
            .flat_map(|ring| {
                ring.iter()
                    .zip(ring.iter().cycle().skip(1))
                    .map(|(a, b)| [a, b].map(|p| DVec2::from(p.map(f64::from))))
                    .collect::<Vec<_>>()
            })
            .collect();
        let distance = |p: DVec2| {
            sides
                .iter()
                .map(|[a, b]| {
                    let side = b - a;
                    let along = (p - a).dot(side) / side.length_squared().max(f64::MIN_POSITIVE);

                    p.distance(a + side * along.clamp(0.0, 1.0))
                })
                .fold(f64::INFINITY, f64::min)
        };
        // Along the southern and the northern sides, straight in the source's CRS
        let furthest = [1e6, 2.5e6]
            .into_iter()
            .flat_map(|y| (0..=200).map(move |k| DVec2::new(side * (f64::from(k) / 100.0 - 1.0), y)))
            .map(|p| distance(mercator_units(crs.inverse(p))))
            .fold(0.0, f64::max);

        // Half a unit of bend left, and the points rounded to whole units
        assert!(furthest < 1.25, "the ring goes {furthest} units from the side");
    }

    #[test]
    fn a_side_that_bends_one_way_then_the_other_is_followed() {
        // From 20° W, 20° S to 20° E, 20° N, straight in longitudes and latitudes: in Web Mercator an S about its
        // middle, which lies on the straight segment
        let grid = lon_lat_grid(None);
        let regrid = Regrid::new(TILES, &grid).expect("a grid");
        let source = GridTile {
            url: String::new(),
            corner: DVec2::new(-90.0, 90.0),
            size: DVec2::splat(180.0),
        };
        let mut layer = LayerWriter::default();
        let mut body = Vec::new();
        let none = std::iter::empty::<(&str, Value)>();
        // 180 units a degree
        let line = vec![[70 * 180, 110 * 180], [110 * 180, 70 * 180]];

        layer.feature(None, GeometryType::Line, none, &[line]);
        layer.finish("l", 180 * 180, &mut body);

        let made = regrid.tile((0, 0, 0), &[source], &[body]).expect("a tile");
        let points = rings_of(&made).concat();
        // 10° N, a quarter from the end: EPSG:3857's northing 1 118 889.975 (cs2cs), over half a world of
        // 20 037 508.343, 2048 units
        let expected = 2048.0 - 1_118_889.975 / 20_037_508.343 * 2048.0;
        let x = 2048.0 + 10.0 / 360.0 * 4096.0;
        let y = points
            .windows(2)
            .map(|pair| [pair[0], pair[1]].map(|p| p.map(f64::from)))
            .find(|[a, b]| (a[0]..=b[0]).contains(&x))
            .map(|[a, b]| a[1] + (x - a[0]) / (b[0] - a[0]) * (b[1] - a[1]))
            .expect("the line there");

        assert!((y - expected).abs() < 1.0, "{y} for {expected}");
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

    /// Whether the tile of the whole world made from a ring in EPSG:3413 covers the point at `lon` and `lat` (degrees)
    fn covers(ring: &[[f64; 2]], lon: f64, lat: f64) -> bool {
        let at = mercator(lon, lat) * EXTENT;

        arctic_rings(ring, (0, 0, 0))
            .iter()
            .any(|ring| is_inside(ring, at.x, at.y))
    }

    /// Whether the polygons of the whole world's tile, their holes left out, cover the point at `lon` and `lat`
    /// (degrees), made from rings in EPSG:3413 (metres): an outline then its holes
    fn covers_but_holes(rings: &[Vec<[f64; 2]>], lon: f64, lat: f64) -> bool {
        let at = mercator(lon, lat) * EXTENT;
        let tile = arctic_polygon(rings, (0, 0, 0));

        mvt::polygons(tile.iter().map(Vec::as_slice)).iter().any(|polygon| {
            let (outline, holes) = polygon.split_first().expect("an outline");

            is_inside(outline, at.x, at.y) && !holes.iter().any(|hole| is_inside(hole, at.x, at.y))
        })
    }

    #[test]
    fn a_sea_round_the_pole_keeps_the_ice_round_it_and_its_islands_out() {
        // Squares round the pole, their corners at 70° N and at 80° N (cs2cs EPSG:4326 EPSG:3413): the sea's sides go up
        // to 76° N, the ice's to 83° N
        let square = |side: f64| vec![[side, -side], [side, side], [-side, side], [-side, -side]];
        let sea = square(1_547_098.478);
        // From 4° W to 4° E, 74° to 77° N, across the longitude the sea begins at; the same at 180°
        let island = [
            [1_144_254.742, -1_316_314.505],
            [1_316_314.505, -1_144_254.742],
            [1_067_222.480, -927_722.348],
            [927_722.348, -1_067_222.480],
        ];
        let opposite: Vec<[f64; 2]> = island.iter().map(|[x, y]| [-x, -y]).collect();

        for start in 0..4 {
            let mut ice = square(767_861.606);

            ice.rotate_left(start);
            ice.reverse();

            let rings = [
                sea.clone(),
                ice,
                island.iter().rev().copied().collect(),
                opposite.iter().rev().copied().collect(),
            ];

            for lon in (-170..=170).step_by(20).map(f64::from) {
                assert!(
                    covers_but_holes(&rings, lon, 78.5),
                    "sea at {lon}, the ice from {start}"
                );
                assert!(!covers_but_holes(&rings, lon, 84.0), "ice at {lon}, from {start}");
            }
            for lon in [-179.0, -2.0, 2.0, 179.0] {
                assert!(!covers_but_holes(&rings, lon, 75.5), "island at {lon}");
            }
        }
    }

    #[test]
    fn a_sea_most_of_the_way_round_the_pole_keeps_its_island_out() {
        // The polar stereographic projection: the distance to the pole by the latitude (cs2cs EPSG:4326 EPSG:3413), the
        // angle by the longitude
        let at = |lon: f64, from_pole: f64| {
            let angle = (lon + 45.0).to_radians();

            [from_pole * angle.sin(), -from_pole * angle.cos()]
        };
        let (at_70, at_80) = (1_547_098.478 * 2_f64.sqrt(), 767_861.606 * 2_f64.sqrt());
        let round = |k: i32| 100.0 + 20.0 * f64::from(k);
        // From 100° E eastwards to 20° E, then back nearer to the pole
        let sea: Vec<[f64; 2]> = (0..=14)
            .map(|k| at(round(k), at_70))
            .chain((0..=14).rev().map(|k| at(round(k), at_80)))
            .collect();
        // Round 0°, some 74° to 76° N, turning the other way: a hole
        let island = vec![at(5.0, 1.5e6), at(5.0, 1.8e6), at(-5.0, 1.8e6), at(-5.0, 1.5e6)];
        let rings = [sea, island];

        assert!(
            [-90.0, 150.0, -15.0, 15.0]
                .iter()
                .all(|&lon| covers_but_holes(&rings, lon, 75.0))
        );
        assert!(!covers_but_holes(&rings, 0.0, 75.0));
    }

    #[test]
    fn a_corner_past_web_mercators_latitudes_but_not_at_the_pole_is_a_corner_like_any_other() {
        // Projected by PROJ (cs2cs EPSG:4326 EPSG:3413)
        // 0° E and 40° E, both at 70° N
        let (west_corner, east_corner) = ([1_547_098.478, -1_547_098.478], [2_179_601.924, -190_690.459]);
        let one_peak = [west_corner, east_corner, [196_374.923, -91_571.130]]; // 20° E, 88° N
        let two_peaks = [
            west_corner,
            [177_490.387, -124_280.107],   // 10° E, 88° N
            [1_480_797.712, -690_507.313], // 20° E, 75° N
            [209_292.707, -56_079.812],    // 30° E, 88° N
            east_corner,
        ];

        // A triangle, not the rectangle a corner at the pole would make
        assert!(covers(&one_peak, 20.0, 84.0));
        assert_eq!([2.0, 38.0].map(|lon| covers(&one_peak, lon, 84.0)), [false; 2]);
        // Both peaks, and the hollow between them
        assert_eq!([10.0, 30.0].map(|lon| covers(&two_peaks, lon, 84.0)), [true; 2]);
        assert_eq!([2.0, 20.0, 38.0].map(|lon| covers(&two_peaks, lon, 84.0)), [false; 3]);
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
