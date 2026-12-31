//! Tactical graphics (#266): the lines and areas of a plan from their symbol code and their control points. The code
//! in either form: MIL-STD-2525C's 15 letters (`GFGPGLB----KUSX`), or the numeric SIDC of MIL-STD-2525D and E, APP-6D
//! and E (20 digits, its symbol set 25: control measures, `10032500001101000000`). The graphics as GeoJSON for the
//! map's layers (`addTacticalGraphics`): boundaries with their echelon, phase lines named at both ends, axes of
//! advance (main and supporting attacks) as arrows, areas (assembly areas, objectives, areas of operations) named in
//! their middle. Colored by the identity (friend, hostile, neutral, unknown), dashed when planned. Laid out in metres
//! east and north of their first point: for a plan's scale.

use glam::DVec2;
use isard_geodesy::crs::longitude_near;
use serde::{Deserialize, Serialize};

use super::sidc::Sidc;

/// The Earth's mean radius, metres
const EARTH_RADIUS: f64 = 6_371_008.8;

/// Radians per degree
const RAD: f64 = std::f64::consts::PI / 180.0;

/// The kinds of graphics drawn, by their function in the SIDC
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(isard_api, api(union, module = "defense", rename_all = "kebab-case"))]
pub enum TacticalKind {
    /// A boundary between two units, its echelon written at its middle
    Boundary,
    /// A phase line, named at both ends
    PhaseLine,
    /// The axis of advance of the main attack, a filled arrow
    MainAttack,
    /// The axis of advance of a supporting attack, an outlined arrow
    SupportingAttack,
    /// An assembly area (`AA`)
    AssemblyArea,
    /// An objective (`OBJ`)
    Objective,
    /// An area of operations, or a general area (the letters' `GAG---`)
    Area,
}

/// What a graphic is drawn as
#[derive(Clone, Copy)]
enum Identity {
    Friend,
    Hostile,
    Neutral,
    Unknown,
}

impl Identity {
    /// The standard's hues (blue, red, green, yellow), in isard's own darker shades: thin lines on a light map
    const fn color(self) -> &'static str {
        match self {
            Self::Friend => "#1c4f9c",
            Self::Hostile => "#d10a11",
            Self::Neutral => "#00873e",
            Self::Unknown => "#b38600",
        }
    }
}

/// What a SIDC says of a graphic: its kind, its identity, whether it is planned, its echelon
struct Decoded {
    kind: TacticalKind,
    identity: Identity,
    planned: bool,
    echelon: Option<&'static str>,
}

/// The kind of a function identifier (the SIDC's letters 5 to 10, MIL-STD-2525C), if one drawn
fn kind_of_function(function: &str) -> Option<TacticalKind> {
    Some(match function {
        "GLB---" => TacticalKind::Boundary,
        "GLP---" => TacticalKind::PhaseLine,
        "OLAGM-" => TacticalKind::MainAttack,
        "OLAGS-" => TacticalKind::SupportingAttack,
        "GAA---" => TacticalKind::AssemblyArea,
        "OAO---" => TacticalKind::Objective,
        "SAO---" | "GAG---" => TacticalKind::Area,
        _ => return None,
    })
}

/// The kind of an entity (the numeric SIDC's digits 11 to 16, symbol set 25), if one drawn
fn kind_of_entity(entity: &str) -> Option<TacticalKind> {
    Some(match entity {
        "110100" => TacticalKind::Boundary,
        "140300" => TacticalKind::PhaseLine,
        "151403" => TacticalKind::MainAttack,
        "151404" => TacticalKind::SupportingAttack,
        "150200" | "150300" => TacticalKind::AssemblyArea,
        "151700" => TacticalKind::Objective,
        "120100" => TacticalKind::Area,
        _ => return None,
    })
}

/// The identity of a MIL-STD-2525C affiliation (the second letter): assumed friends as friends, suspects and jokers
/// and fakers as hostiles, the pending and the unknown as unknown
const fn identity_of_affiliation(affiliation: char) -> Identity {
    match affiliation {
        'F' | 'A' | 'D' | 'M' => Identity::Friend,
        'H' | 'S' | 'J' | 'K' => Identity::Hostile,
        'N' | 'L' => Identity::Neutral,
        _ => Identity::Unknown,
    }
}

/// The identity of the numeric SIDC's standard identity (its fourth digit): 0 pending, 1 unknown, 2 assumed friend,
/// 3 friend, 4 neutral, 5 suspect, 6 hostile
const fn identity_of_digit(standard_identity: char) -> Identity {
    match standard_identity {
        '2' | '3' => Identity::Friend,
        '4' => Identity::Neutral,
        '5' | '6' => Identity::Hostile,
        _ => Identity::Unknown,
    }
}

/// The echelon written on a boundary, by the numeric SIDC's amplifier (its digits 9 and 10)
fn echelon_of(amplifier: &str) -> Option<&'static str> {
    Some(match amplifier {
        "11" => "Ø",
        "12" => "•",
        "13" => "••",
        "14" => "•••",
        "15" => "I",
        "16" => "II",
        "17" => "III",
        "18" => "X",
        "21" => "XX",
        "22" => "XXX",
        "23" => "XXXX",
        "24" => "XXXXX",
        "25" => "XXXXXX",
        "26" => "++",
        _ => return None,
    })
}

/// The echelon written on a boundary, by a letter SIDC's size (its twelfth character, MIL-STD-2525C)
const fn echelon_of_size(size: char) -> Option<&'static str> {
    Some(match size {
        'A' => "Ø",
        'B' => "•",
        'C' => "••",
        'D' => "•••",
        'E' => "I",
        'F' => "II",
        'G' => "III",
        'H' => "X",
        'I' => "XX",
        'J' => "XXX",
        'K' => "XXXX",
        'L' => "XXXXX",
        'M' => "XXXXXX",
        'N' => "++",
        _ => return None,
    })
}

/// A SIDC read, in either form; none for a graphic not drawn here
fn decode(sidc: &str) -> Option<Decoded> {
    // The character at a place of the code, which `Sidc::read` made ASCII and of its full length
    let at = |code: &str, index: usize| char::from(code.as_bytes()[index]);

    match Sidc::read(sidc)? {
        Sidc::Digits(code) => {
            if &code[4..6] != "25" {
                return None;
            }

            Some(Decoded {
                kind: kind_of_entity(&code[10..16])?,
                identity: identity_of_digit(at(&code, 3)),
                // Its status: 1 planned or anticipated
                planned: at(&code, 6) == '1',
                echelon: echelon_of(&code[8..10]),
            })
        }
        Sidc::Letters(code) => {
            if !code.starts_with('G') {
                return None;
            }

            Some(Decoded {
                kind: kind_of_function(&code[4..10])?,
                identity: identity_of_affiliation(at(&code, 1)),
                // Its status: A anticipated or planned
                planned: at(&code, 3) == 'A',
                echelon: echelon_of_size(at(&code, 11)),
            })
        }
    }
}

/// What a graphic says beside its geometry
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[cfg_attr(isard_api, api(record, module = "defense", json))]
pub struct TacticalOptions {
    /// Its name: a phase line's (`BLUE`, written `PL BLUE`), an area's, an objective's
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// A boundary's echelon, as written on it (`XX` for divisions, `III` for regiments; default the SIDC's)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub echelon: Option<String>,
    /// An axis's width at its start, metres (default a tenth of its length)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
}

/// The properties of a graphic's lines, areas and labels
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[cfg_attr(isard_api, api(record, module = "defense", json))]
pub struct TacticalProperties {
    /// What the graphic is
    #[cfg_attr(isard_api, api(ts = "TacticalKind"))]
    pub kind: TacticalKind,
    /// Its symbol code, as given
    pub sidc: String,
    /// Its identity's color, as CSS writes it
    pub color: String,
    /// Planned (the SIDC's status: `A` in letters, 1 in digits): its lines dashed
    pub planned: bool,
    /// A label's text
    pub text: String,
}

/// A feature's geometry, as GeoJSON writes it: positions are longitude, latitude
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(tag = "type")]
pub enum Geometry {
    /// A label's place
    Point {
        /// Its position
        coordinates: [f64; 2],
    },
    /// A line, or an area's outline
    LineString {
        /// Its positions in order
        coordinates: Vec<[f64; 2]>,
    },
    /// A filled area
    Polygon {
        /// Its rings, the outer one first
        coordinates: Vec<Vec<[f64; 2]>>,
    },
}

/// A line, an area or a label of a graphic, as a GeoJSON feature
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(tag = "type", rename = "Feature")]
pub struct Feature {
    /// Where it is
    pub geometry: Geometry,
    /// What it is drawn with
    pub properties: TacticalProperties,
}

/// Features together, as a GeoJSON feature collection
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(tag = "type", rename = "FeatureCollection")]
pub struct FeatureCollection {
    /// The features, in the order they are drawn
    pub features: Vec<Feature>,
}

/// A graphic as GeoJSON: its lines (outlines included), its areas filled (an axis of the main attack), its labels
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[cfg_attr(isard_api, api(record, module = "defense", json))]
pub struct TacticalGraphic {
    /// Its lines, the outlines of its arrows and areas among them
    #[cfg_attr(isard_api, api(ts = "FeatureCollection<TacticalProperties>"))]
    pub lines: FeatureCollection,
    /// Its filled areas
    #[cfg_attr(isard_api, api(ts = "FeatureCollection<TacticalProperties>"))]
    pub areas: FeatureCollection,
    /// Its labels, each a point with its text
    #[cfg_attr(isard_api, api(ts = "FeatureCollection<TacticalProperties>"))]
    pub labels: FeatureCollection,
}

/// The kind of graphic a SIDC names, if one drawn here: in letters, its scheme `G` (tactical graphics) and its
/// function; in digits, its symbol set 25 (control measures) and its entity
#[must_use]
pub fn kind(sidc: &str) -> Option<TacticalKind> {
    decode(sidc).map(|decoded| decoded.kind)
}

/// Metres east and north of an origin, and back (a plan's scale: some tens of kilometres)
struct Local {
    origin: DVec2,
    /// Metres per degree of longitude and of latitude at the origin
    metres_per_degree: DVec2,
}

impl Local {
    fn around([lon, lat]: [f64; 2]) -> Self {
        Self {
            origin: DVec2::new(lon, lat),
            metres_per_degree: DVec2::new((lat * RAD).cos() * EARTH_RADIUS * RAD, EARTH_RADIUS * RAD),
        }
    }

    fn metres(&self, lon_lat: [f64; 2]) -> DVec2 {
        (DVec2::from(lon_lat) - self.origin) * self.metres_per_degree
    }

    fn lon_lat(&self, metres: DVec2) -> [f64; 2] {
        (self.origin + metres / self.metres_per_degree).into()
    }
}

/// The unit direction from `a` to `b` (zero when they are the same point)
fn direction(a: DVec2, b: DVec2) -> DVec2 {
    let along = b - a;
    let length = along.length();

    if length > 0.0 { along / length } else { along }
}

/// A path (two points at least) without its last `length` metres, the points passed on the way back left out
fn shortened(mut path: Vec<DVec2>, length: f64) -> Vec<DVec2> {
    let mut rest = length;

    while let [.., before, end] = path[..] {
        let stretch = before.distance(end);
        let last = path.len() - 1;

        if stretch >= rest || last == 1 {
            path[last] = end - direction(before, end) * rest;
            break;
        }
        path.truncate(last);
        rest -= stretch;
    }

    path
}

/// An axis of advance as an arrow along its points (two at least, from its start to its tip), isard's own simple arrow,
/// not the standard's drawing: its body narrowing from `width` to two thirds of
/// it, its head at the last point twice as wide as the body there and one and a half times as long as the body is wide,
/// a third of the axis at most
fn arrow(points: &[[f64; 2]], width: Option<f64>) -> Vec<[f64; 2]> {
    let local = Local::around(points[0]);
    let path: Vec<DVec2> = points.iter().map(|&point| local.metres(point)).collect();
    let length: f64 = path.windows(2).map(|pair| pair[0].distance(pair[1])).sum();
    let start = width.unwrap_or(length / 10.0);
    let end = start * 2.0 / 3.0;
    let head = (end * 1.5).min(length / 3.0);
    let tip = path[path.len() - 1];
    let body = shortened(path, head);
    let end_of_body = body.len() - 1;
    let neck = body[end_of_body];

    let mut along = 0.0;
    let mut left = Vec::with_capacity(body.len());
    let mut right = Vec::with_capacity(body.len());

    // Half widths along the body, its sides offset (mitered at its bends)
    for (i, &point) in body.iter().enumerate() {
        if i > 0 {
            along += point.distance(body[i - 1]);
        }

        let narrowed = (along / (length - head).max(1.0)).min(1.0);
        let width = start + (end - start) * narrowed;
        let half = width / 2.0;
        let before = if i == 0 {
            direction(body[0], body[1])
        } else {
            direction(body[i - 1], point)
        };
        let after = if i == end_of_body {
            before
        } else {
            direction(point, body[i + 1])
        };
        // Across the bend: the sum of the normals of the stretches before and after
        let across = DVec2::new(-(before.y + after.y), before.x + after.x);
        let across_length = if across.length() > 0.0 { across.length() } else { 1.0 };
        let cos = across.dot(before.perp()) / across_length;
        let offset = across * (half / cos.abs().max(0.5)) / across_length;

        left.push(point + offset);
        right.push(point - offset);
    }

    let side = direction(neck, tip).perp() * end;
    let first = left[0];

    left.into_iter()
        .chain([neck + side, tip, neck - side])
        .chain(right.into_iter().rev())
        .chain([first])
        .map(|point| local.lon_lat(point))
        .collect()
}

/// The point halfway along a line, measured in metres: a degree of longitude is shorter than one of latitude
fn middle(points: &[[f64; 2]]) -> [f64; 2] {
    let local = Local::around(points[0]);
    let points: Vec<DVec2> = points.iter().map(|&point| local.metres(point)).collect();
    let half = points.windows(2).map(|pair| pair[0].distance(pair[1])).sum::<f64>() / 2.0;
    let mut walked = 0.0;

    for pair in points.windows(2) {
        let length = pair[0].distance(pair[1]);

        if walked + length >= half {
            let along = if length > 0.0 { (half - walked) / length } else { 0.0 };

            return local.lon_lat(pair[0] + (pair[1] - pair[0]) * along);
        }
        walked += length;
    }

    local.lon_lat(points[0])
}

/// The mean of a closed ring's points
fn mean_of(ring: &[[f64; 2]]) -> [f64; 2] {
    let points = &ring[..ring.len() - 1];
    let sum: DVec2 = points.iter().copied().map(DVec2::from).sum();

    #[expect(clippy::cast_precision_loss, reason = "a ring's number of points")]
    (sum / points.len().max(1) as f64).into()
}

/// A tactical graphic from its SIDC (`GFGPGLB--------` in letters, `10032500001101000000` in digits) and its control
/// points (longitude, latitude): a line's points in order, an axis's from its start to its tip, an area's ring. None
/// for a SIDC not drawn here (see `kind`) or fewer than two points
#[must_use]
pub fn graphic(sidc: &str, points: &[[f64; 2]], options: &TacticalOptions) -> Option<TacticalGraphic> {
    let decoded = decode(sidc)?;
    // On the same side of the antimeridian as the first point (past ±180° then): the graphic does not go round the
    // Earth
    let from = points.first()?[0];
    let points: Vec<[f64; 2]> = points
        .iter()
        .map(|&[lon, lat]| [longitude_near(lon, from), lat])
        .collect();
    let points = points.as_slice();
    let (&first, &last) = (points.first()?, points.get(1..)?.last()?);
    let name = options.name.as_deref().unwrap_or("");
    let base = TacticalProperties {
        kind: decoded.kind,
        sidc: sidc.to_owned(),
        color: decoded.identity.color().to_owned(),
        planned: decoded.planned,
        text: String::new(),
    };
    let line = |coordinates: Vec<[f64; 2]>| Feature {
        geometry: Geometry::LineString { coordinates },
        properties: base.clone(),
    };
    let label = |at: [f64; 2], text: &str| Feature {
        geometry: Geometry::Point { coordinates: at },
        properties: TacticalProperties {
            text: text.to_owned(),
            ..base.clone()
        },
    };
    let (lines, areas, labels) = match decoded.kind {
        TacticalKind::Boundary => {
            let echelon = options
                .echelon
                .as_deref()
                .or(decoded.echelon)
                .filter(|echelon| !echelon.is_empty());

            (
                vec![line(points.to_vec())],
                vec![],
                echelon
                    .map(|echelon| label(middle(points), echelon))
                    .into_iter()
                    .collect(),
            )
        }
        TacticalKind::PhaseLine => {
            let text = format!("PL {name}");

            (
                vec![line(points.to_vec())],
                vec![],
                vec![label(first, text.trim()), label(last, text.trim())],
            )
        }
        TacticalKind::MainAttack | TacticalKind::SupportingAttack => {
            let ring = arrow(points, options.width);
            // The main attack's arrow filled, the supporting attack's outlined
            let filled = (decoded.kind == TacticalKind::MainAttack).then(|| Feature {
                geometry: Geometry::Polygon {
                    coordinates: vec![ring.clone()],
                },
                properties: base.clone(),
            });
            let named = (!name.is_empty()).then(|| label(middle(points), name));

            (
                vec![line(ring)],
                filled.into_iter().collect(),
                named.into_iter().collect(),
            )
        }
        TacticalKind::AssemblyArea | TacticalKind::Objective | TacticalKind::Area => {
            let mut ring = points.to_vec();

            #[expect(
                clippy::float_cmp,
                reason = "a ring is closed when its last position is its first, exactly"
            )]
            let open = last != first;

            if open {
                ring.push(first);
            }

            let prefix = match decoded.kind {
                TacticalKind::AssemblyArea => "AA",
                TacticalKind::Objective => "OBJ",
                _ => "",
            };
            let named = label(mean_of(&ring), format!("{prefix} {name}").trim());

            (vec![line(ring)], vec![], vec![named])
        }
    };

    Some(TacticalGraphic {
        lines: FeatureCollection { features: lines },
        areas: FeatureCollection { features: areas },
        labels: FeatureCollection { features: labels },
    })
}

/// Several graphics as one: their lines, areas and labels together
#[must_use]
pub fn merge(graphics: impl IntoIterator<Item = TacticalGraphic>) -> TacticalGraphic {
    let mut all = TacticalGraphic::default();

    for graphic in graphics {
        all.lines.features.extend(graphic.lines.features);
        all.areas.features.extend(graphic.areas.features);
        all.labels.features.extend(graphic.labels.features);
    }

    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_graphic_across_the_antimeridian_does_not_go_round_the_earth() {
        let axis = [[179.9, -17.0], [-179.9, -17.0]];
        let drawn = graphic("GFGPOLAGM------", &axis, &TacticalOptions::default()).expect("an axis of advance");
        let Geometry::LineString { coordinates } = &drawn.lines.features[0].geometry else {
            panic!("the arrow's outline");
        };

        assert!(
            coordinates.iter().all(|[lon, _]| (179.8..180.2).contains(lon)),
            "{coordinates:?}"
        );
    }

    /// Degrees of longitude on the equator for metres
    fn degrees(metres: f64) -> f64 {
        metres / (EARTH_RADIUS * RAD)
    }

    #[test]
    fn an_arrow_s_head_goes_back_over_the_points_close_to_its_tip() {
        // An axis due east with a last stretch of 100 m, a tenth of its head: 10.1 km long, 1,010 m wide at its start,
        // its body two thirds of it at its end, its head one and a half times that, 1,010 m
        let ring = arrow(&[0.0, 5000.0, 10_000.0, 10_100.0].map(|x| [degrees(x), 0.0]), None);
        let metres: Vec<[f64; 2]> = ring
            .iter()
            .map(|&[lon, lat]| [lon, lat].map(|v| (v * EARTH_RADIUS * RAD).round()))
            .collect();

        // The left side, the head, the right side back: never backwards, never across itself
        assert_eq!(
            metres,
            [
                [0.0, 505.0],
                [5000.0, 412.0],
                [9090.0, 337.0],
                [9090.0, 673.0],
                [10_100.0, 0.0],
                [9090.0, -673.0],
                [9090.0, -337.0],
                [5000.0, -412.0],
                [0.0, -505.0],
                [0.0, 505.0],
            ]
        );
    }

    #[test]
    fn the_middle_of_a_line_is_measured_in_metres() {
        // At 60° N a degree of longitude is half one of latitude: the line is 1.5 degrees of latitude long, its middle
        // a quarter up its second stretch
        let [lon, lat] = middle(&[[5.0, 60.0], [6.0, 60.0], [6.0, 61.0]]);

        assert!((lon - 6.0).abs() < 1e-9 && (lat - 60.25).abs() < 1e-9, "{lon} {lat}");
    }
}
