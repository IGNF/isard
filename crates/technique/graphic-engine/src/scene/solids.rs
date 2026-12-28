//! Small flat-shaded solids made in code, for the models isard draws without a file (the trees and the street
//! furniture a vector basemap places): solids of revolution around the vertical, boxes, parts joined. Their triangles
//! are in glTF's axes (y up, z the model's front, x its left), so that a model made of them is read as a decoded glTF
//! is.

/// A point: x, y, z
pub type Point = [f64; 3];

/// A solid: its triangles, three corners each, counter-clockwise seen from outside
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Solid {
    /// Its triangles' corners
    pub triangles: Vec<[Point; 3]>,
}

impl Solid {
    /// A solid of revolution around the vertical: rings of (height, radius) from the bottom up, each with `sides`
    /// sides, a point at the top when its radius is 0, its bottom closed. A degenerate face (two corners at the apex)
    /// is left out
    #[must_use]
    pub fn revolved(rings: &[[f64; 2]], sides: u32) -> Self {
        let at = |k: u32, [height, radius]: [f64; 2]| {
            let angle = f64::from(k) / f64::from(sides) * std::f64::consts::TAU;

            [angle.cos() * radius, height, angle.sin() * radius]
        };
        let mut solid = Self::default();

        for pair in rings.windows(2) {
            let [below, ring] = [pair[0], pair[1]];

            for k in 0..sides {
                let [a, b] = [at(k, below), at(k + 1, below)];
                let [c, d] = [at(k, ring), at(k + 1, ring)];

                solid.face([a, c, b]);
                solid.face([b, c, d]);
            }
        }
        // The bottom, seen from below
        if let Some(&base) = rings.first()
            && base[1] > 0.0
        {
            for k in 0..sides {
                solid.face([[0.0, base[0], 0.0], at(k, base), at(k + 1, base)]);
            }
        }

        solid
    }

    /// A box from `min` to `max`, its faces outward
    #[must_use]
    pub fn cuboid([x0, y0, z0]: Point, [x1, y1, z1]: Point) -> Self {
        // Each face's four corners, counter-clockwise seen from outside
        let faces = [
            [[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]],
            [[x0, y0, z1], [x0, y1, z1], [x0, y1, z0], [x0, y0, z0]],
            [[x0, y1, z0], [x0, y1, z1], [x1, y1, z1], [x1, y1, z0]],
            [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
            [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
            [[x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]],
        ];
        let triangles = faces.iter().flat_map(|&[a, b, c, d]| [[a, b, c], [a, c, d]]).collect();

        Self { triangles }
    }

    /// Parts of one color joined into one solid
    #[must_use]
    pub fn joined(parts: impl IntoIterator<Item = Self>) -> Self {
        let triangles = parts.into_iter().flat_map(|part| part.triangles).collect();

        Self { triangles }
    }

    /// A triangle added, unless it has no area
    fn face(&mut self, [a, b, c]: [Point; 3]) {
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let normal = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];

        if normal.iter().any(|&n| n != 0.0) {
            self.triangles.push([a, b, c]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cone_has_its_sides_and_its_bottom() {
        let cone = Solid::revolved(&[[0.0, 1.0], [2.0, 0.0]], 4);

        assert_eq!(
            cone.triangles.len(),
            4 + 4,
            "4 sides (the apex's degenerate halves left out), 4 at the bottom"
        );
    }

    /// How far the normal of a triangle points away from `inside`
    fn outward([a, b, c]: [Point; 3], inside: Point) -> f64 {
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let normal = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];

        (0..3).map(|i| normal[i] * (a[i] - inside[i])).sum()
    }

    #[test]
    fn a_cone_s_triangles_face_out() {
        let cone = Solid::revolved(&[[0.0, 1.0], [2.0, 0.0]], 8);

        // A point on the axis, between the base (0) and the apex (2)
        assert!(cone.triangles.iter().all(|&t| outward(t, [0.0, 0.5, 0.0]) > 0.0));
    }

    #[test]
    fn a_box_has_twelve_triangles_facing_out() {
        let cuboid = Solid::cuboid([0.0; 3], [1.0; 3]);

        assert_eq!(cuboid.triangles.len(), 12);
        assert!(cuboid.triangles.iter().all(|&t| outward(t, [0.5; 3]) > 0.0));
    }
}
