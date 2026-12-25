//! Geometries that each keep their own type, in flat arrays: what the page makes GeoJSON objects of (a `GeoPackage`'s
//! features), where a layer takes columns of one kind (`geometry`). The arrays cross to JavaScript as they are, and
//! their positions are converted to another CRS in one call.

use super::geometry::Position;

/// Geometries one after the other, each its shape and its positions
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MixedGeometries {
    /// Each geometry's type then its counts, from the outermost. The types are WKB's: 1 a point (no count), 2 a line and
    /// 4 a multipoint (positions), 3 a polygon and 5 a multiline (rings or lines, then each one's positions), 6 a
    /// multipolygon (polygons, then each one as a polygon's counts), 7 a collection (geometries, then each one); 0 for a
    /// feature without a geometry
    pub shapes: Vec<u32>,
    /// x, y of each position, interleaved
    pub positions: Vec<f64>,
    /// The height of each position, NaN for one without
    pub heights: Vec<f64>,
}

impl MixedGeometries {
    /// Writes a position of the current geometry
    pub fn position(&mut self, (x, y, z): Position) {
        self.positions.extend([x, y]);
        self.heights.push(z.unwrap_or(f64::NAN));
    }

    /// Writes a geometry with `write`; one that fails is written as none, what it had written taken back
    pub fn geometry<E>(&mut self, write: impl FnOnce(&mut Self) -> Result<(), E>) {
        let (shapes, positions) = (self.shapes.len(), self.heights.len());

        if write(self).is_err() {
            self.shapes.truncate(shapes);
            self.positions.truncate(2 * positions);
            self.heights.truncate(positions);
            self.none();
        }
    }

    /// Writes a feature without a geometry
    pub fn none(&mut self) {
        self.shapes.push(0);
    }
}
