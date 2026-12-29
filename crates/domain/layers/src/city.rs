//! The city: which buildings are landmarks, drawn as monuments (no office windows, floodlit at night), the roofs a
//! building's data says (OpenStreetMap's `roof:shape`), and what is drawn of a city:
//!
//! - `extrusion`: the buildings extruded with their roofs, and their layer
//! - `volumes`: the volumes between a floor and a ceiling (airspace, corridors, range rings)
//! - `models`: a glTF, COLLADA or IFC model drawn at many positions
//! - `placed`: the trees, street lamps and furniture a vector tile's data places
//! - `tiles3d` (feature `tiles3d`): the contents of 3D Tiles
//! - `splats`: a file of Gaussian splats placed by hand, as a tileset of one tile

pub mod extrusion;
pub mod ifc;
pub mod models;
#[cfg(feature = "native")]
pub mod native;
pub mod placed;
#[cfg(feature = "tiles3d")]
pub mod splats;
#[cfg(feature = "tiles3d")]
pub mod tiles3d;
pub mod volumes;

use extrusion::{GENERATED_ROOF, RoofShape};

/// How the buildings' roofs are made: from their data (`roof:shape`, `roof:height`; flat without), generated where
/// they have none, or all flat (the SDK's `RoofMode`)
#[cfg_attr(isard_api, api(union, rename_all = "lowercase"))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RoofMode {
    /// From their data, flat without
    #[default]
    Data,
    /// From their data, generated from their outline without
    Generated,
    /// All flat
    Flat,
}

/// OpenStreetMap's `roof:shape` as a roof drawn: those isard does not draw as the nearest of them
#[must_use]
pub fn roof_shape(shape: &str) -> Option<RoofShape> {
    Some(match shape {
        "flat" | "skillion" => RoofShape::Flat,
        "hipped" | "half-hipped" | "side_hipped" | "dome" | "onion" => RoofShape::Hipped,
        // Walls at both ends, up to the ridge
        "gabled" | "saltbox" | "round" => RoofShape::Gabled,
        "pyramidal" | "cone" => RoofShape::Pyramidal,
        // A gambrel has two slopes a side as a mansard, but walls at both ends: the slopes are preferred
        "mansard" | "gambrel" => RoofShape::Mansard,
        _ => return None,
    })
}

/// A building's roof as an extrusion layer's style names it (`roof`): one of OpenStreetMap's `roof:shape` (those isard
/// does not draw as the nearest of them), `generated` from its outline (`GENERATED_ROOF`), else 0 (flat)
#[must_use]
pub fn roof_of_style(shape: &str) -> u8 {
    if shape == "generated" {
        return GENERATED_ROOF;
    }

    roof_shape(shape).map_or(0, RoofShape::number)
}

/// A building's roof by the `mode`, from its `roof:shape` (`shape`): the number of the shape drawn
/// (`RoofShape::number`), `GENERATED_ROOF` where it has none known and the mode generates one, 0 for none (flat)
#[must_use]
pub fn roof_number(shape: Option<&str>, mode: RoofMode) -> u8 {
    match (mode, shape.and_then(roof_shape)) {
        (RoofMode::Data | RoofMode::Generated, Some(known)) => known.number(),
        (RoofMode::Generated, None) => GENERATED_ROOF,
        (RoofMode::Flat, _) | (RoofMode::Data, None) => 0,
    }
}

/// A box: west, north, east, south (tile units, y down)
type Box2 = [f64; 4];

/// The bounding box of a ring
fn box_of(ring: &[[i32; 2]]) -> Box2 {
    ring.iter().fold(
        [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY],
        |[x0, y0, x1, y1], &[x, y]| {
            let (x, y) = (f64::from(x), f64::from(y));

            [x0.min(x), y0.min(y), x1.max(x), y1.max(y)]
        },
    )
}

/// The mean of a ring's corners (its last point left out when it is the first again)
fn middle_of(ring: &[[i32; 2]]) -> [f64; 2] {
    let closed = ring.len() > 1 && ring.first() == ring.last();
    let corners = &ring[..ring.len() - usize::from(closed)];
    let n = corners.len().max(1) as f64;
    let [x, y] = corners
        .iter()
        .fold([0.0, 0.0], |[x, y], &[px, py]| [x + f64::from(px), y + f64::from(py)]);

    [x / n, y / n]
}

/// Whether a point lies in the ring of `points` points `at` gives, by its crossings with the line east of the point; the
/// ring closed or not
fn in_ring(points: usize, at: impl Fn(usize) -> [f64; 2], [px, py]: [f64; 2]) -> bool {
    let mut inside = false;

    for i in 0..points {
        let ([xi, yi], [xj, yj]) = (at(i), at((i + points - 1) % points));

        if (yi > py) != (yj > py) && px < (xj - xi) * (py - yi) / (yj - yi) + xi {
            inside = !inside;
        }
    }

    inside
}

/// Whether a point lies in rings, even-odd: the holes cut out
#[must_use]
pub fn in_rings<'a>(rings: impl IntoIterator<Item = &'a [[i32; 2]]>, p: [f64; 2]) -> bool {
    rings.into_iter().fold(false, |inside, ring| {
        inside != in_ring(ring.len(), |i| ring[i].map(f64::from), p)
    })
}

/// Whether a building's rings hold one of the landmarks' points
fn holds_landmark(rings: &[&[[i32; 2]]], points: &[[f64; 2]]) -> bool {
    let Some(outer) = rings.first() else {
        return false;
    };
    let [x0, y0, x1, y1] = box_of(outer);

    points
        .iter()
        .any(|&[px, py]| px >= x0 && px <= x1 && py >= y0 && py <= y1 && in_rings(rings.iter().copied(), [px, py]))
}

/// The buildings that are landmarks, among `buildings` (each its rings, tile units): those holding a landmark's point,
/// and the parts of those (a building whose middle is inside one of them, or that holds one's middle: the stage tower,
/// the dome). Their walls along each other are drawn alike, not one floodlit fighting a dark one as the view moves; a
/// neighbour against a landmark's wall, its middle outside, is none
#[must_use]
pub fn landmark_buildings(buildings: &[Vec<&[[i32; 2]]>], points: &[[f64; 2]]) -> Vec<bool> {
    let mut found: Vec<bool> = buildings.iter().map(|rings| holds_landmark(rings, points)).collect();

    if !found.contains(&true) {
        return found;
    }

    // Each building's outline read once: its box and its middle
    let outlines: Vec<(Box2, [f64; 2])> = buildings
        .iter()
        .map(|rings| {
            rings
                .first()
                .map_or(([0.0; 4], [0.0; 2]), |outer| (box_of(outer), middle_of(outer)))
        })
        .collect();
    let holding: Vec<usize> = (0..buildings.len()).filter(|&i| found[i]).collect();

    for l in holding {
        let ([lx0, ly0, lx1, ly1], l_middle) = outlines[l];

        for (i, &([x0, y0, x1, y1], middle)) in outlines.iter().enumerate() {
            if found[i] || x1 < lx0 || x0 > lx1 || y1 < ly0 || y0 > ly1 {
                continue;
            }
            if in_rings(buildings[l].iter().copied(), middle) || in_rings(buildings[i].iter().copied(), l_middle) {
                found[i] = true;
            }
        }
    }

    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x0: i32, y0: i32, x1: i32, y1: i32) -> Vec<[i32; 2]> {
        vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
    }

    #[test]
    fn a_roof_is_its_data_s_shape_generated_or_flat_by_the_mode() {
        assert_eq!(roof_number(Some("gabled"), RoofMode::Data), 3);
        assert_eq!(roof_number(Some("dome"), RoofMode::Generated), 2);
        // Unknown or missing: flat from the data, generated if asked
        assert_eq!(roof_number(Some("flat-ish"), RoofMode::Data), 0);
        assert_eq!(roof_number(None, RoofMode::Generated), GENERATED_ROOF);
        assert_eq!(roof_number(Some("gabled"), RoofMode::Flat), 0);
        // A building whose data says "generated" is not taken at its word
        assert_eq!(roof_number(Some("generated"), RoofMode::Data), 0);
        assert_eq!(roof_number(Some("wave"), RoofMode::Generated), GENERATED_ROOF);
    }

    #[test]
    fn the_buildings_holding_a_landmark_and_their_parts_not_their_neighbour() {
        let points = [[150.0, 150.0], [600.0, 600.0]];
        let held =
            |rings: &[Vec<[i32; 2]>]| holds_landmark(&rings.iter().map(Vec::as_slice).collect::<Vec<_>>(), &points);

        assert!(held(&[square(100, 100, 200, 200)]));
        assert!(!held(&[square(300, 300, 400, 400)]));
        // In a courtyard: not held
        assert!(!held(&[square(500, 500, 700, 700), square(550, 550, 650, 650)]));

        // Its stage tower inside it, a wing holding its middle; not its neighbour against its wall
        let (hall, tower, wing, neighbour) = (
            square(100, 100, 200, 200),
            square(170, 100, 200, 130),
            square(120, 120, 180, 400),
            square(200, 100, 300, 200),
        );
        let buildings: Vec<Vec<&[[i32; 2]]>> = [&hall, &tower, &wing, &neighbour].map(|b| vec![b.as_slice()]).into();

        assert_eq!(
            landmark_buildings(&buildings, &[[110.0, 110.0]]),
            [true, true, true, false]
        );
        assert_eq!(landmark_buildings(&buildings, &[]), [false; 4]);
    }
}
