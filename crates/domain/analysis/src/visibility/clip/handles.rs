//! The handles of the clipping volume over the map (`ClipVolume`'s `handles`): the outline of its edges, a handle on
//! each of its sides, its top and its bottom to size it and one at its middle to move it, on the screen; and what a
//! drag of one of them changes of the volume. The page draws them and follows the pointer.

use super::{ClipVolume, from_center};
use glam::{DVec2, DVec3};
use isard_geodesy::crs::longitude_near;
use serde::Serialize;
use std::f64::consts::TAU;

/// Metres a side, a radius or a height keeps at least
const SMALLEST: f64 = 0.2;
/// Segments of a cylinder's outline
const ROUND: usize = 48;

/// Where the volume stands: the body's radius (metres) and the relief's altitude under its foot's center
#[derive(Clone, Copy, Debug)]
pub struct Ground {
    /// The body's radius (metres)
    pub radius: f64,
    /// The relief's altitude under the volume (metres), 0 where none is loaded
    pub relief: f64,
    /// Where the relief draws the sea level there (metres, `isard_map::map::Map::sea_level`)
    pub sea: f64,
}

/// A drag of a handle, on the screen (CSS pixels)
#[derive(Clone, Copy, Debug)]
pub struct Drag {
    /// Where the handle was pressed
    pub start: DVec2,
    /// Where the pointer is now
    pub now: DVec2,
    /// The spot of the ground under the pointer when it pressed the handle, then now (degrees); None off the ground
    pub ground: Option<(DVec2, DVec2)>,
}

/// What a drag changes of the page's volume: its fields to put in place of the former ones
#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Changed {
    #[serde(skip_serializing_if = "Option::is_none")]
    position: Option<[f64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    polygon: Option<Vec<[f64; 2]>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    width: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    length: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    radius: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    height: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    altitude: Option<f64>,
}

/// A handle: where it stands (metres east, north and up of the foot's center) and what it changes
struct Handle {
    at: DVec3,
    action: Action,
}

/// What dragging a handle does
enum Action {
    /// Sizes the volume by the metres dragged along a direction
    Size(DVec3, Side),
    /// Moves a vertex of the polygon with the ground under the pointer
    Vertex(usize),
    /// Moves the whole volume with the ground under the pointer
    Move,
}

/// The side a handle sizes: a box's face (its width's or its length's), a cylinder's rim, the top or the bottom face
#[derive(Clone, Copy)]
enum Side {
    Width,
    Length,
    Rim,
    Top,
    Bottom,
}

/// Degrees of longitude and latitude a metre east and north at `origin`, on a body of `radius` metres
fn degrees_a_metre(origin: DVec2, radius: f64) -> DVec2 {
    DVec2::new(1.0 / (radius * origin.y.to_radians().cos()), 1.0 / radius).map(f64::to_degrees)
}

/// The point `metres` east and north of `origin` (degrees)
fn moved(origin: DVec2, metres: DVec2, radius: f64) -> DVec2 {
    origin + metres * degrees_a_metre(origin, radius)
}

impl ClipVolume {
    /// The volume's edges and handles on the screen, as the page draws them: how many edges, the four numbers of each
    /// (its ends), then three numbers a handle (its place, 1 for the one that moves the volume, else 0). NaN for an
    /// edge or a handle out of sight. `project` gives the screen point of a longitude, a latitude and a height above
    /// the relief
    #[must_use]
    pub fn handles_on_screen(&self, ground: Ground, project: impl Fn(f64, f64, f64) -> Option<[f64; 2]>) -> Vec<f64> {
        let screen = |at: DVec3| self.on_screen(at, ground, &project);
        let edges = self.edges(ground.radius);
        let mut numbers = vec![edges.len() as f64];

        for [from, to] in edges {
            let ends = screen(from).zip(screen(to));

            numbers.extend(ends.map_or([f64::NAN; 4], |(from, to)| [from.x, from.y, to.x, to.y]));
        }
        for handle in self.handles(ground.radius) {
            let at = screen(handle.at).unwrap_or(DVec2::NAN);
            let moves = matches!(handle.action, Action::Move);

            numbers.extend([at.x, at.y, f64::from(u8::from(moves))]);
        }

        numbers
    }

    /// What dragging the handle `index` (in the order of `handles_on_screen`) changes of the volume it was pressed on;
    /// None when the drag says nothing (off the ground, along a direction seen end on)
    #[must_use]
    pub fn dragged(
        &self,
        index: usize,
        drag: Drag,
        ground: Ground,
        project: impl Fn(f64, f64, f64) -> Option<[f64; 2]>,
    ) -> Option<Changed> {
        let handle = self.handles(ground.radius).into_iter().nth(index)?;

        if let Action::Size(along, side) = handle.action {
            // Where the handle goes a metre that way, on the screen: pixels per metre along it
            let from = self.on_screen(handle.at, ground, &project)?;
            let pixels = self.on_screen(handle.at + along, ground, &project)? - from;
            let squared = pixels.length_squared();
            let metres = (squared > 1e-6).then(|| (drag.now - drag.start).dot(pixels) / squared)?;

            return Some(self.sized(side, metres, along.truncate(), ground.radius));
        }

        // As far as the ground under the pointer moved from the spot grabbed
        let (grabbed, now) = drag.ground?;
        let now = DVec2::new(longitude_near(now.x, grabbed.x), now.y);
        let metres = (now - grabbed) / degrees_a_metre(grabbed, ground.radius);

        Some(match handle.action {
            Action::Vertex(moving) => self.with_vertices(|index, vertex| {
                if index == moving {
                    moved(vertex, metres, ground.radius)
                } else {
                    vertex
                }
            }),
            _ => self.moved(metres, ground.radius),
        })
    }

    /// A point of the volume (metres east, north and up of its foot's center) on the screen
    fn on_screen(
        &self,
        at: DVec3,
        ground: Ground,
        project: impl Fn(f64, f64, f64) -> Option<[f64; 2]>,
    ) -> Option<DVec2> {
        let base = self.base();
        let place = moved(self.center(), at.truncate(), ground.radius);
        let from = base
            .altitude_reference
            .unwrap_or_default()
            .origin(|| ground.relief, || ground.sea);

        // `project` measures from the relief under the volume
        project(
            place.x,
            place.y,
            base.altitude.unwrap_or(0.0) + from - ground.relief + at.z,
        )
        .map(DVec2::from_array)
    }

    /// The outline of the volume's foot (metres east and north of its center)
    fn foot(&self, radius: f64) -> Vec<DVec2> {
        match self {
            Self::Cylinder(volume) => (0..ROUND)
                .map(|k| DVec2::from_angle(TAU * k as f64 / ROUND as f64) * volume.radius)
                .collect(),
            Self::Polygon(volume) => {
                let center = self.center();

                volume
                    .polygon
                    .iter()
                    .map(|vertex| from_center(*vertex, center) / degrees_a_metre(center, radius))
                    .collect()
            }
            Self::Box(volume) => {
                let [across, along] = axes(volume.heading);
                let (half_width, half_length) = (across * volume.width / 2.0, along * volume.length / 2.0);

                vec![
                    -half_width - half_length,
                    half_width - half_length,
                    half_width + half_length,
                    half_length - half_width,
                ]
            }
        }
    }

    /// The edges: the foot's and the top's outlines, and the uprights at their corners (four of a cylinder's)
    fn edges(&self, radius: f64) -> Vec<[DVec3; 2]> {
        let foot = self.foot(radius);
        let height = self.base().height;
        let corners = if matches!(self, Self::Cylinder(_)) {
            ROUND / 4
        } else {
            1
        };
        let ring = |up: f64| {
            let ends = foot.iter().cycle().skip(1);

            foot.iter()
                .zip(ends)
                .map(move |(from, to)| [from.extend(up), to.extend(up)])
        };
        let uprights = foot
            .iter()
            .step_by(corners)
            .map(|at| [at.extend(0.0), at.extend(height)]);

        ring(0.0).chain(ring(height)).chain(uprights).collect()
    }

    /// The handles: the sides', the top's and the bottom's, the one that moves the volume
    fn handles(&self, radius: f64) -> Vec<Handle> {
        let height = self.base().height;
        let mut handles = self.side_handles(radius);

        handles.extend([
            Handle {
                at: DVec3::Z * height,
                action: Action::Size(DVec3::Z, Side::Top),
            },
            Handle {
                at: DVec3::ZERO,
                action: Action::Size(DVec3::NEG_Z, Side::Bottom),
            },
            Handle {
                at: DVec3::Z * height / 2.0,
                action: Action::Move,
            },
        ]);

        handles
    }

    /// The handles on the sides: a box's four faces, a cylinder's rim, a polygon's vertices
    fn side_handles(&self, radius: f64) -> Vec<Handle> {
        let middle = self.base().height / 2.0;
        let sizing = |outward: DVec2, metres: f64, side: Side| Handle {
            at: (outward * metres).extend(middle),
            action: Action::Size(outward.extend(0.0), side),
        };

        match self {
            Self::Cylinder(volume) => vec![sizing(DVec2::X, volume.radius, Side::Rim)],
            Self::Polygon(_) => self
                .foot(radius)
                .into_iter()
                .enumerate()
                .map(|(index, at)| Handle {
                    at: at.extend(0.0),
                    action: Action::Vertex(index),
                })
                .collect(),
            Self::Box(volume) => {
                let [across, along] = axes(volume.heading);

                vec![
                    sizing(-across, volume.width / 2.0, Side::Width),
                    sizing(across, volume.width / 2.0, Side::Width),
                    sizing(-along, volume.length / 2.0, Side::Length),
                    sizing(along, volume.length / 2.0, Side::Length),
                ]
            }
        }
    }

    /// The volume with a side moved `metres` outward, along `outward` for a box's face
    fn sized(&self, side: Side, metres: f64, outward: DVec2, radius: f64) -> Changed {
        let grown = |size: f64| (size + metres).max(SMALLEST);
        let base = self.base();
        let height = grown(base.height);

        match (side, self) {
            (Side::Top, _) => Changed {
                height: Some(height),
                ..Changed::default()
            },
            (Side::Bottom, _) => Changed {
                height: Some(height),
                altitude: Some(base.altitude.unwrap_or(0.0) - (height - base.height)),
                ..Changed::default()
            },
            (Side::Rim, Self::Cylinder(volume)) => Changed {
                radius: Some(grown(volume.radius)),
                ..Changed::default()
            },
            // The center half-way along the move, on the side of the face moved: the opposite face where it was
            (Side::Width, Self::Box(volume)) => {
                let width = grown(volume.width);
                let shift = outward * (width - volume.width) / 2.0;

                Changed {
                    width: Some(width),
                    ..self.moved(shift, radius)
                }
            }
            (Side::Length, Self::Box(volume)) => {
                let length = grown(volume.length);
                let shift = outward * (length - volume.length) / 2.0;

                Changed {
                    length: Some(length),
                    ..self.moved(shift, radius)
                }
            }
            // A side the shape does not have: no such handle
            _ => Changed::default(),
        }
    }

    /// The volume moved `metres` east and north
    fn moved(&self, metres: DVec2, radius: f64) -> Changed {
        match self {
            Self::Polygon(_) => self.with_vertices(|_, vertex| moved(vertex, metres, radius)),
            _ => Changed {
                position: Some(moved(self.center(), metres, radius).to_array()),
                ..Changed::default()
            },
        }
    }

    /// A polygon with its vertices changed by `change` (their index, their degrees)
    fn with_vertices(&self, change: impl Fn(usize, DVec2) -> DVec2) -> Changed {
        let Self::Polygon(volume) = self else {
            return Changed::default();
        };
        let polygon = volume
            .polygon
            .iter()
            .enumerate()
            .map(|(index, vertex)| change(index, DVec2::from_array(*vertex)).to_array())
            .collect();

        Changed {
            polygon: Some(polygon),
            ..Changed::default()
        }
    }
}

/// The directions across and along a box's heading (degrees), east and north
fn axes(heading: Option<f64>) -> [DVec2; 2] {
    let (sin, cos) = heading.unwrap_or(0.0).to_radians().sin_cos();

    [DVec2::new(cos, -sin), DVec2::new(sin, cos)]
}
