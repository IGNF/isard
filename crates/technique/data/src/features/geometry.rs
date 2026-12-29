//! A layer's geometry in GeoArrow's layout: one kind of multi geometry for all its features (a single geometry is a
//! multi of one part), its positions end to end and, at each level, where each entry's parts start.

/// What a layer's geometry is: GeoArrow's multipoint, multilinestring or multipolygon
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A feature's points
    Points,
    /// A feature's lines, a line's positions
    Lines,
    /// A feature's polygons, a polygon's rings, a ring's positions
    Polygons,
}

impl Kind {
    /// How many levels of offsets split its positions: 1 for points, 2 for lines, 3 for polygons
    #[must_use]
    pub fn levels(self) -> usize {
        match self {
            Self::Points => 1,
            Self::Lines => 2,
            Self::Polygons => 3,
        }
    }
}

/// A position as a reader meets it: x, y and its third coordinate when it has one
pub type Position = (f64, f64, Option<f64>);

/// A layer's geometry: its positions in the CRS they were read in (the reader says which), x and y interleaved
#[derive(Clone, Debug, PartialEq)]
pub struct Geometry {
    /// Points, lines or polygons
    pub kind: Kind,
    /// x, y of each position, interleaved
    pub positions: Vec<f64>,
    /// In the source's unit, metres where its format says so, one per position (0 for one without); None when no
    /// position has a third coordinate
    pub heights: Option<Vec<f64>>,
    /// The offsets from the outermost: points [feature → position]; lines [feature → line, line → position];
    /// polygons [feature → polygon, polygon → ring, ring → position]. Each one entry longer than what it splits, from 0
    pub offsets: Vec<Vec<u32>>,
}

impl Geometry {
    /// How many features it holds: as many as its outermost offsets split
    #[must_use]
    pub fn features(&self) -> usize {
        self.offsets.first().map_or(0, |outer| outer.len().saturating_sub(1))
    }

    /// How many positions it holds
    #[must_use]
    pub fn positions(&self) -> usize {
        self.positions.len() / 2
    }
}

/// A geometry written feature by feature, part by part (`GeometryWriter::feature`, then `part` or `polygon` and
/// `position`), closed by `finish`. What a reader writes, whatever it reads
#[derive(Debug)]
pub struct GeometryWriter {
    kind: Kind,
    positions: Vec<f64>,
    heights: Option<Vec<f64>>,
    offsets: Vec<Vec<u32>>,
}

impl GeometryWriter {
    /// An empty geometry of a kind
    #[must_use]
    pub fn new(kind: Kind) -> Self {
        Self {
            kind,
            positions: Vec::new(),
            heights: None,
            offsets: vec![Vec::new(); kind.levels()],
        }
    }

    /// Its kind
    #[must_use]
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// The positions written so far
    fn count(&self) -> u32 {
        (self.positions.len() / 2) as u32
    }

    /// The entries of a level written so far
    fn entries(&self, level: usize) -> u32 {
        self.offsets.get(level).map_or(0, |l| l.len() as u32)
    }

    /// The next feature starts: its points, lines or polygons are those written until the next
    pub fn feature(&mut self) {
        let start = match self.kind {
            Kind::Points => self.count(),
            Kind::Lines | Kind::Polygons => self.entries(1),
        };

        self.offsets[0].push(start);
    }

    /// A line starts (lines), or a ring of the current polygon (polygons): the positions written until the next
    pub fn part(&mut self) {
        let level = self.kind.levels() - 1;
        let start = self.count();

        if level > 0 {
            self.offsets[level].push(start);
        }
    }

    /// A polygon starts (polygons): its rings are the parts written until the next
    pub fn polygon(&mut self) {
        if self.kind == Kind::Polygons {
            let rings = self.entries(2);

            self.offsets[1].push(rings);
        }
    }

    /// A position, with its third coordinate if it has one (a height; those before the first one at 0)
    pub fn position(&mut self, x: f64, y: f64, z: Option<f64>) {
        // An empty point (WKB writes it NaN, NaN; GeoJSON `[]`) or a position cut short is none
        if !x.is_finite() || !y.is_finite() {
            return;
        }
        if z.is_some() && self.heights.is_none() {
            self.heights = Some(vec![0.0; self.positions.len() / 2]);
        }
        self.positions.extend([x, y]);
        if let Some(heights) = &mut self.heights {
            heights.push(z.filter(|z| z.is_finite()).unwrap_or(0.0));
        }
    }

    /// A point of the current feature: written for the points, left out of the lines and the polygons
    pub fn write_point(&mut self, (x, y, z): Position) {
        if self.kind == Kind::Points {
            self.position(x, y, z);
        }
    }

    /// A line of the current feature: written for the lines, left out of the points and the polygons
    pub fn write_line(&mut self, line: &[Position]) {
        if self.kind == Kind::Lines {
            self.part();
            for &(x, y, z) in line {
                self.position(x, y, z);
            }
        }
    }

    /// A polygon of the current feature, its outer ring first: written for the polygons, its rings as lines for the
    /// lines, left out of the points
    pub fn write_polygon(&mut self, rings: &[Vec<Position>]) {
        if self.kind == Kind::Points {
            return;
        }
        self.polygon();
        for ring in rings {
            self.part();
            for &(x, y, z) in ring {
                self.position(x, y, z);
            }
        }
    }

    /// The geometry, each level closed by the count of the next
    #[must_use]
    pub fn finish(mut self) -> Geometry {
        let levels = self.offsets.len();

        for level in 0..levels {
            let end = if level + 1 < levels {
                self.entries(level + 1)
            } else {
                self.count()
            };

            self.offsets[level].push(end);
        }

        Geometry {
            kind: self.kind,
            positions: self.positions,
            heights: self.heights,
            offsets: self.offsets,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_polygon_with_a_hole_and_a_feature_without_geometry() {
        let mut writer = GeometryWriter::new(Kind::Polygons);

        writer.feature();
        writer.polygon();
        for ring in [[0.0, 1.0], [0.25, 0.5]] {
            writer.part();
            for (x, y) in [(ring[0], ring[0]), (ring[1], ring[0]), (ring[1], ring[1])] {
                writer.position(x, y, None);
            }
        }
        writer.feature();

        let geometry = writer.finish();

        assert_eq!(geometry.offsets, [vec![0, 1, 1], vec![0, 2], vec![0, 3, 6]]);
        assert_eq!(geometry.features(), 2);
        assert_eq!(geometry.heights, None);
    }

    #[test]
    fn heights_start_at_the_first_position_that_has_one() {
        let mut writer = GeometryWriter::new(Kind::Points);

        writer.feature();
        writer.position(1.0, 2.0, None);
        writer.position(3.0, 4.0, Some(35.0));
        writer.position(5.0, 6.0, Some(f64::NAN));

        assert_eq!(writer.finish().heights, Some(vec![0.0, 35.0, 0.0]));
    }
}
