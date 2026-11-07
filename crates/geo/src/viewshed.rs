//! Viewshed: what can be seen from points. What the page sets (the observers, each within its range, all around or one
//! way only, and the look of the result), where an observer's eye stands in the local frame, the planes of its cube of
//! depths, and the segments of its cone's outline drawn in 3D. The engines draw the cube and compare with it

use crate::view::camera::{View, mercator};
use crate::view::tiles::TileId;
use glam::{DVec2, DVec3};

/// Observers at most
pub const OBSERVERS: usize = 16;
/// Steps of a cone's outline's arc at the range
const STEPS: usize = 24;

/// What the page set: the observers and the look of the result
#[derive(Clone, Debug)]
pub struct Settings {
    /// The points the view is taken from
    pub observers: Vec<Observer>,
    /// What some observer sees is tinted with this color (RGB 0-1)
    pub visible: [f32; 3],
    /// What is hidden from all those that reach it with this one (RGB 0-1)
    pub hidden: [f32; 3],
    /// The tint's opacity (0-1)
    pub opacity: f32,
    /// The color of the cones' edges drawn in 3D, if they are
    pub outline: Option<[f32; 3]>,
    /// A coverage at this altitude (metres, as the relief's altitudes) in place of the surfaces' tint: the plane at that
    /// altitude (the shell round the globe) tinted where the observers see it and where they reach it hidden (a
    /// radar's coverage of an aircraft flying there), left out under the relief
    pub altitude: Option<f64>,
}

impl Settings {
    /// From the page's numbers: 8 per observer (16 at most): longitude, latitude (degrees), metres above the ground,
    /// range (metres), then to look one way only heading, tilt, angles of view across and up (degrees), the heading
    /// NaN to look all around; the colors seen and hidden (RGB 0-1), the opacity, the outline's color (RGB 0-1, or
    /// empty)
    #[must_use]
    pub fn new(observers: &[f64], visible: &[f32], hidden: &[f32], opacity: f32, outline: &[f32]) -> Self {
        let rgb = |c: &[f32]| [0, 1, 2].map(|i| c.get(i).copied().unwrap_or(0.0).clamp(0.0, 1.0));
        let finite = |v: f64, default: f64| if v.is_finite() { v } else { default };
        let observers = observers
            .as_chunks::<8>()
            .0
            .iter()
            .take(OBSERVERS)
            .map(|o| Observer {
                position: DVec2::new(finite(o[0], 0.0), finite(o[1], 0.0).clamp(-85.0, 85.0)),
                height: finite(o[2], 1.7).clamp(0.0, 10_000.0),
                range: finite(o[3], 1000.0).clamp(1.0, 100_000.0),
                cone: o[4].is_finite().then(|| Cone {
                    heading: o[4],
                    tilt: finite(o[5], 0.0).clamp(-89.0, 89.0),
                    across: finite(o[6], 60.0).clamp(1.0, 179.0),
                    up: finite(o[7], 40.0).clamp(1.0, 179.0),
                }),
            })
            .collect();

        Self {
            observers,
            visible: rgb(visible),
            hidden: rgb(hidden),
            opacity: if opacity.is_finite() {
                opacity.clamp(0.0, 1.0)
            } else {
                0.5
            },
            outline: (outline.len() >= 3).then(|| rgb(outline)),
            altitude: None,
        }
    }
}

/// A point the view is taken from
#[derive(Clone, Copy, Debug)]
pub struct Observer {
    /// Longitude, latitude (degrees)
    pub position: DVec2,
    /// Metres above the ground
    pub height: f64,
    /// Metres around the observer
    pub range: f64,
    /// One way only, or all around
    pub cone: Option<Cone>,
}

/// An observer in the local frame of a view: its eye, the frame's units per metre there, its range and the near and
/// far planes of its cube (units of the local frame)
#[derive(Clone, Copy, Debug)]
pub struct Eye {
    /// The observer's eye
    pub eye: DVec3,
    /// Units of the local frame per metre there
    pub per_metre: f64,
    /// The observer's range
    pub range: f64,
    /// The near plane of its cube
    pub near: f64,
    /// The far plane of its cube
    pub far: f64,
}

impl Observer {
    /// Its eye in the local frame of `view`, `ground` the relief's altitude under it (metres, 0 without)
    #[must_use]
    pub fn eye(&self, view: &View, ground: f64) -> Eye {
        let per_metre = view.pixels_per_metre(self.position.y);
        let range = self.range * per_metre;

        Eye {
            eye: view.geodetic(DVec3::new(self.position.x, self.position.y, ground + self.height)),
            per_metre,
            range,
            near: (0.2 * per_metre).max(range / 20_000.0),
            far: range * 1.05,
        }
    }
}

/// One way only: heading (degrees clockwise from north), tilt (degrees above the horizon), angles of view across and
/// up (degrees)
#[derive(Clone, Copy, Debug)]
pub struct Cone {
    /// Degrees clockwise from north
    pub heading: f64,
    /// Degrees above the horizon
    pub tilt: f64,
    /// The angle of view across (degrees)
    pub across: f64,
    /// The angle of view up (degrees)
    pub up: f64,
}

impl Cone {
    /// Its axes in the local frame (x east, y south, z up): right, up, forward
    #[must_use]
    pub fn axes(&self) -> [DVec3; 3] {
        let (heading, tilt) = (self.heading.to_radians(), self.tilt.to_radians());
        let forward = DVec3::new(heading.sin() * tilt.cos(), -heading.cos() * tilt.cos(), tilt.sin());
        let right = DVec3::new(heading.cos(), heading.sin(), 0.0);

        [right, forward.cross(right), forward]
    }

    /// Tangents of its half angles, across and up
    #[must_use]
    pub fn tangents(&self) -> (f64, f64) {
        (
            (self.across / 2.0).to_radians().tan(),
            (self.up / 2.0).to_radians().tan(),
        )
    }

    /// The segments of its fan from `eye`, `range` long (units of the local frame): its left and right edges and its
    /// axis, then the arc at the range between the edges. The whole pyramid of a wide vertical field of view would
    /// mostly stand in the sky and under the ground; the fan shows the direction, the width, the range, the height and
    /// the tilt
    pub fn outline(&self, eye: DVec3, range: f64, out: &mut Vec<[DVec3; 2]>) {
        let [right, _, forward] = self.axes();
        let (tx, _) = self.tangents();
        let at = |x: f64| eye + (right * x * tx + forward).normalize() * range;

        for x in [-1.0, 0.0, 1.0] {
            out.push([eye, at(x)]);
        }

        for step in 0..STEPS {
            let (s, t) = (step as f64 / STEPS as f64, (step + 1) as f64 / STEPS as f64);

            out.push([at(2.0 * s - 1.0), at(2.0 * t - 1.0)]);
        }
    }
}

/// Tiles of the relief's mesh round the observers at most (the finest levels left out past it)
pub const RELIEF_TILES: usize = 384;
/// Levels the relief's mesh round the observers goes past its elevation tiles' (each a 16 × 16 grid over 256 × 256
/// samples: 4 levels to draw them all)
const PAST_ELEVATION: u8 = 2;

/// The relief round the observers, which their cubes are drawn with whatever the view shows (an observer off screen):
/// the tiles of its mesh within their ranges, finer nearer to them (a tile split while an observer is within its width
/// of it, down to `PAST_ELEVATION` levels past the elevation's `max_z`), coarse levels first and `RELIEF_TILES` at
/// most; and the elevation tiles they take their heights from (at most `max_z`). On a body of `circumference` metres
#[must_use]
pub fn relief_tiles<'a>(
    observers: impl IntoIterator<Item = &'a Observer>,
    circumference: f64,
    max_z: u8,
) -> (Vec<TileId>, Vec<TileId>) {
    let at: Vec<(DVec2, f64, f64)> = observers
        .into_iter()
        .map(|o| {
            // Mercator units to metres there
            (
                mercator(o.position.x, o.position.y),
                circumference * o.position.y.to_radians().cos(),
                o.range,
            )
        })
        .collect();
    let mut mesh = Vec::new();
    // Level by level: coarse levels first, the finest left out past `RELIEF_TILES`
    let mut level = vec![TileId::new(0, 0, 0)];

    while !level.is_empty() {
        let mut next = Vec::new();

        for (i, &tile) in level.iter().enumerate() {
            let (min, max) = tile.bounds();
            // Within an observer's range; within the tile's width of one (metres from it to the tile's nearest point)
            let (mut within, mut near) = (false, false);

            for &(m, metres, range) in &at {
                let d = (min - m).max(m - max).max(DVec2::ZERO).length() * metres;

                within |= d <= range;
                near |= d <= range && d < (max.x - min.x) * metres;
            }

            if !within {
                continue;
            }
            if near
                && tile.z < max_z.saturating_add(PAST_ELEVATION)
                && mesh.len() + next.len() + (level.len() - i) + 3 <= RELIEF_TILES
            {
                next.extend(tile.children());
            } else {
                mesh.push(tile);
            }
        }
        level = next;
    }

    let heights: std::collections::HashSet<TileId> =
        mesh.iter().map(|&t| crate::raster::cache::at_most(t, max_z)).collect();

    (mesh, heights.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn observers_from_numbers() {
        let s = Settings::new(
            &[
                2.0,
                48.0,
                f64::NAN,
                500.0,
                90.0,
                10.0,
                60.0,
                40.0,
                3.0,
                47.0,
                2.0,
                100.0,
                f64::NAN,
                0.0,
                0.0,
                0.0,
            ],
            &[0.0, 1.0, 0.0],
            &[2.0],
            f32::NAN,
            &[],
        );

        assert_eq!(s.observers.len(), 2);
        assert!((s.observers[0].height - 1.7).abs() < 1e-12);
        assert!(s.observers[0].cone.is_some() && s.observers[1].cone.is_none());
        assert_eq!(s.hidden, [1.0, 0.0, 0.0]);
        assert!((s.opacity - 0.5).abs() < 1e-6 && s.outline.is_none());
    }

    #[test]
    fn a_cone_looks_along_its_heading() {
        let cone = Cone {
            heading: 90.0,
            tilt: 0.0,
            across: 90.0,
            up: 40.0,
        };
        let [right, up, forward] = cone.axes();

        // East, then the right is south (y), up is up
        assert!((forward - DVec3::X).length() < 1e-9);
        assert!((right - DVec3::Y).length() < 1e-9);
        assert!((up - DVec3::Z).length() < 1e-9 || (up + DVec3::Z).length() < 1e-9);
        assert!((cone.tangents().0 - 1.0).abs() < 1e-9);

        let mut segments = Vec::new();

        cone.outline(DVec3::ZERO, 10.0, &mut segments);
        assert_eq!(segments.len(), 3 + STEPS);
        assert!(segments.iter().flatten().all(|p| p.length() <= 10.0 + 1e-9));
    }

    fn radar(range: f64) -> Observer {
        Observer {
            position: DVec2::new(5.904, 45.1261),
            height: 15.0,
            range,
            cone: None,
        }
    }

    #[test]
    fn the_relief_round_an_observer_is_finer_near_it_and_covers_its_range() {
        let circumference = 40_075_016.7;
        let (tiles, heights) = relief_tiles(&[radar(40_000.0)], circumference, 15);
        let here = mercator(5.904, 45.1261);
        let holding = |m: DVec2| {
            tiles.iter().find(|t| {
                let (min, max) = t.bounds();

                (min.x..max.x).contains(&m.x) && (min.y..max.y).contains(&m.y)
            })
        };

        assert!(tiles.len() <= RELIEF_TILES);
        // At the observer the finest level (past the elevation's), 30 km away a coarse one, 100 km away none
        assert_eq!(holding(here).map(|t| t.z), Some(17));
        assert!(heights.iter().all(|t| t.z <= 15) && heights.len() < tiles.len());
        assert!(
            holding(here + DVec2::new(30_000.0 / (circumference * 45.1261_f64.to_radians().cos()), 0.0))
                .is_some_and(|t| t.z < 12)
        );
        assert!(
            holding(here + DVec2::new(100_000.0 / (circumference * 45.1261_f64.to_radians().cos()), 0.0)).is_none()
        );
    }

    #[test]
    fn the_tiles_do_not_overlap() {
        let (tiles, _) = relief_tiles(&[radar(40_000.0), radar(5_000.0)], 40_075_016.7, 15);
        let overlap = tiles.iter().any(|a| {
            tiles
                .iter()
                .any(|b| a != b && a.z < b.z && (b.x >> (b.z - a.z)) == a.x && (b.y >> (b.z - a.z)) == a.y)
        });

        assert!(!overlap);
    }
}
