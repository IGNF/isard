//! Lines of sight: whether a point sees another, and where the first surface stands between them. The engines draw the
//! solid scene's depth from the first point looking at the second through a narrow view (`view`): the depth of its
//! middle pixel is that of the first surface along the line, read back as a fraction of it (`fraction`). What the page
//! gives and gets is read and built here: a line's ends (`LineOfSightEnds`), what it measured with the relief's
//! profile under it (`LineOfSightResult`), a line drawn (`LineOfSightOptions`, kept as a `SightLine`). The relief's
//! altitude comes from a function the engine gives: this crate does not know the layers. The lines a map draws are
//! `drawn::SightLines`

pub mod drawn;

use super::viewshed::Reach;
use glam::{DVec2, DVec3, DVec4};
use isard_geodesy::crs::{lon_lat, longitude_near};
use isard_map::camera::{Camera, View};
use serde::{Deserialize, Serialize};

/// Degrees across the view of a line of sight: its middle pixel some fourteen centimetres wide at 5 km
pub const ANGLE: f64 = 0.2;

/// How far short of a line's end its first surface still is the end itself (`sees`): these metres, and this much of the
/// line's length. isard's own choice, no published rule: 4 m at 1 km, 31 m at 10 km
const END_TOLERANCE_METRES: f64 = 1.0;
const END_TOLERANCE_PER_METRE: f64 = 0.003;

/// Metres above the surface drawn under it of the point looking, when the page gives none: eye level
const EYE_HEIGHT: f64 = 1.7;
/// Points of the relief's profile under a line
pub const PROFILE: usize = 64;
/// Metres round a line of sight drawn its relief is loaded within (`SightLine::reach`)
const CORRIDOR: f64 = 100.0;
/// A line drawn up to the first surface in the way, and past it, when the page gives no colors
const VISIBLE: &str = "#2f9e44";
const HIDDEN: &str = "#e03131";
/// CSS pixels across a line drawn when the page gives none, and at most
const WIDTH: f64 = 3.0;
const WIDEST: f64 = 32.0;

/// The view from `from` looking at `to` (the local frame of `view`, `per_metre` its units per metre there): from a
/// tenth of a metre, or the line's two-thousandth, to past `to`: what stands nearer to `from` than that is not seen
/// (2.5 m on a line of 5 km), the price of the depth's precision at the other end. None for a line shorter than a
/// centimetre
#[must_use]
pub fn view(view: &View, (from, to): (DVec3, DVec3), per_metre: f64) -> Option<View> {
    let line = to - from;
    let length = line.length();

    if length < 0.01 * per_metre {
        return None;
    }

    let forward = line / length;
    // Up the vertical, or north for a line straight up or down
    let up = if forward.z.abs() > 0.99 { DVec3::NEG_Y } else { DVec3::Z };
    let near = (0.1 * per_metre).max(length / 2000.0).min(length / 2.0);
    let far = length * 1.02 + per_metre;

    Some(view.looking((from, forward, up), (ANGLE.to_radians(), 1.0), (near, far)))
}

/// The fraction of the line from `from` to `to` before the surface at `depth` (0 to 1, the depth buffer's of `sight`)
/// seen at the middle of `sight`
#[must_use]
pub fn fraction(sight: &View, (from, to): (DVec3, DVec3), depth: f64) -> f64 {
    let p = sight.inverse * DVec4::new(0.0, 0.0, 2.0 * depth - 1.0, 1.0);

    (p.truncate() / p.w - from).length() / (to - from).length()
}

/// Whether the end of a line `metres` long is seen with its first surface at `fraction` of it: that surface at the end
/// itself (a point on the ground, on a roof, a summit the line grazes up to), or short of it by the relief's and the
/// depth's precision at most: `END_TOLERANCE_METRES` and `END_TOLERANCE_PER_METRE` of the line
#[must_use]
pub fn sees(fraction: f64, metres: f64) -> bool {
    fraction >= 1.0 - (END_TOLERANCE_METRES + END_TOLERANCE_PER_METRE * metres) / metres.max(1e-9)
}

/// The ends of a line of sight (`GeoMap.lineOfSight`), each a `SightPoint`: its longitude and latitude (degrees), then
/// metres above what is drawn there (the relief, a roof, a mesh)
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[cfg_attr(isard_api, api(interface))]
pub struct LineOfSightEnds {
    /// The point looking: metres above what is drawn there (the relief, a roof, a mesh), default 1.7 (eye level)
    #[cfg_attr(isard_api, api(required, ts = "SightPoint"))]
    pub from: Vec<f64>,
    /// The point looked at: metres above what is drawn there, default 0 (on it)
    #[cfg_attr(isard_api, api(required, ts = "SightPoint"))]
    pub to: Vec<f64>,
}

/// A line of sight drawn (`GeoMap.addLineOfSight`): its ends, its colors and its width
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(isard_api, api(interface))]
pub struct LineOfSightOptions {
    /// Its ends
    #[serde(flatten)]
    #[cfg_attr(isard_api, api(flatten))]
    pub ends: LineOfSightEnds,
    /// A CSS color for the line up to the first surface in the way, all of it if none (default `#2f9e44`)
    pub visible_color: Option<String>,
    /// A CSS color past that surface (default `#e03131`)
    pub hidden_color: Option<String>,
    /// CSS pixels (default 3)
    pub width: Option<f64>,
}

/// A point of the relief's profile under a line
#[derive(Clone, Debug, Serialize, PartialEq)]
#[cfg_attr(isard_api, api(interface))]
pub struct SightProfilePoint {
    /// Metres from the line's start
    pub distance: f64,
    /// The relief's altitude there (metres), undefined where none is loaded
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ground: Option<f64>,
    /// The line's altitude there (metres)
    pub line: f64,
}

/// The first surface in the way of a line of sight, short of its second point (the relief, the 3D Tiles, the
/// extrusions, the models)
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(isard_api, api(interface))]
pub struct SightObstacle {
    /// Where it stands
    #[cfg_attr(isard_api, api(ts = "LonLat"))]
    pub lon_lat: [f64; 2],
    /// Metres of the line above the ground there, undefined where no relief is loaded
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    /// Metres from the first point
    pub distance: f64,
}

/// What a line of sight measured
#[derive(Clone, Debug, Serialize, PartialEq)]
#[cfg_attr(isard_api, api(interface))]
pub struct LineOfSightResult {
    /// Whether the first point sees the second: nothing in the way, or a surface at the second itself
    pub visible: bool,
    /// Metres from the first point to the second
    pub distance: f64,
    /// The first surface in the way, when the second point is not seen
    #[serde(skip_serializing_if = "Option::is_none")]
    pub obstacle: Option<SightObstacle>,
    /// The ends' altitudes, metres: each its height over the surface drawn under it (the relief, a roof, a mesh)
    #[cfg_attr(isard_api, api(ts = "[from: number, to: number]"))]
    pub altitudes: [f64; 2],
    /// The relief under the line, 64 points from its start to its end
    #[cfg_attr(isard_api, api(required))]
    pub profile: Vec<SightProfilePoint>,
}

/// What an engine measured of a line of sight: the fraction of it before its first surface (Infinity for none), its
/// length (metres), whether its second point is seen, its ends
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SightMeasure {
    /// The fraction of the line before its first surface (Infinity for none)
    pub fraction: f64,
    /// Its length (metres)
    pub metres: f64,
    /// Whether its second point is seen
    pub seen: bool,
    /// Its ends' altitudes (metres)
    pub altitudes: [f64; 2],
    /// Its ends in the local frame of the camera's view
    pub line: (DVec3, DVec3),
    /// Whether it holds for the tiles there now: false once they are all there while it was measured without some
    pub settled: bool,
}

impl LineOfSightEnds {
    /// The page's object read (`lineOfSight`'s)
    ///
    /// # Errors
    ///
    /// When `json` is not a line's ends: `from` or `to` missing, or not numbers
    pub fn from_json(json: &str) -> Result<Self, String> {
        serde_json::from_str(json).map_err(|e| format!("line of sight: {e}"))
    }

    /// The six numbers the engines measure a line from: each end's longitude, latitude and metres above what is
    /// drawn there (1.7 for the point looking, 0 for the point looked at, when the page gives none)
    ///
    /// # Errors
    ///
    /// When an end has no longitude and latitude
    pub fn numbers(&self) -> Result<[f64; 6], String> {
        let point = |numbers: &[f64], height: f64| match *numbers {
            [lon, lat] => Ok([lon, lat, height]),
            [lon, lat, height, ..] => Ok([lon, lat, height]),
            _ => Err("line of sight: a point is a longitude and a latitude, then a height".to_owned()),
        };
        let [from_lon, from_lat, from_height] = point(&self.from, EYE_HEIGHT)?;
        let [to_lon, to_lat, to_height] = point(&self.to, 0.0)?;

        Ok([from_lon, from_lat, from_height, to_lon, to_lat, to_height])
    }
}

/// What the page gets of a line measured in the camera's `view`: the obstacle placed along the line, the relief's
/// profile under it. The line is straight in space: on the globe its middle is lower over the ground than its ends (49 m
/// on 50 km). `ground` gives the relief's altitude at a longitude and a latitude (metres), None where none is loaded
#[must_use]
pub fn result(measure: &SightMeasure, view: &View, ground: impl Fn(f64, f64) -> Option<f64>) -> LineOfSightResult {
    let (from, to) = measure.line;
    let at = |fraction: f64| geodetic(view, from.lerp(to, fraction));
    let profile = (0..PROFILE)
        .map(|index| {
            let fraction = index as f64 / (PROFILE - 1) as f64;
            let point = at(fraction);

            SightProfilePoint {
                distance: measure.metres * fraction,
                ground: ground(point.x, point.y),
                line: point.z,
            }
        })
        .collect();
    let obstacle = (!measure.seen && measure.fraction.is_finite()).then(|| {
        let point = at(measure.fraction);

        SightObstacle {
            lon_lat: [longitude_near(point.x, 0.0), point.y],
            height: ground(point.x, point.y).map(|relief| point.z - relief),
            distance: measure.metres * measure.fraction,
        }
    });

    LineOfSightResult {
        visible: measure.seen,
        distance: measure.metres,
        obstacle,
        altitudes: measure.altitudes,
        profile,
    }
}

/// The longitude, latitude (degrees) and altitude (metres) of a point of the local frame of `view`: `View::geodetic`'s
/// inverse, which places altitudes by the scale at their latitude and leaves the relief's exaggeration out
fn geodetic(view: &View, p: DVec3) -> DVec3 {
    let (under, altitude) = Camera::stand(view, p);
    let degrees = lon_lat(under);

    degrees.extend(altitude * view.vertical / view.pixels_per_metre(degrees.y))
}

/// A line of sight drawn, as an engine keeps it: its ends (`LineOfSightEnds::numbers`), its colors up to the first
/// surface in the way and past it (RGB 0-1), its width (CSS pixels)
#[derive(Clone, Debug, PartialEq)]
pub struct SightLine {
    /// Each end's longitude, latitude and metres above what is drawn there
    pub ends: [f64; 6],
    /// Up to the first surface in the way, then past it
    pub colors: [[f32; 3]; 2],
    /// CSS pixels across
    pub width: f32,
}

/// The lines the page draws read (`setSightLines`'s list of `LineOfSightOptions`), their colors by `rgb` (a CSS
/// color's red, green and blue, None when it is not one: the engine's reader)
///
/// # Errors
///
/// When `json` is not a list of lines, an end has no longitude and latitude, or a color is not a CSS color
pub fn lines_from_json(json: &str, rgb: impl Fn(&str) -> Option<[f32; 3]>) -> Result<Vec<SightLine>, String> {
    let lines: Vec<LineOfSightOptions> = serde_json::from_str(json).map_err(|e| format!("line of sight: {e}"))?;
    let color = |css: &str| rgb(css).ok_or_else(|| format!("line of sight: `{css}` is not a CSS color"));

    lines
        .iter()
        .map(|line| {
            Ok(SightLine {
                ends: line.ends.numbers()?,
                colors: [
                    color(line.visible_color.as_deref().unwrap_or(VISIBLE))?,
                    color(line.hidden_color.as_deref().unwrap_or(HIDDEN))?,
                ],
                width: line
                    .width
                    .filter(|width| width.is_finite() && *width > 0.0)
                    .map_or(WIDTH, |width| width.min(WIDEST)) as f32,
            })
        })
        .collect()
}

impl SightLine {
    /// The relief along the line, which the engines measure it on wherever the view is
    #[must_use]
    pub fn reach(&self) -> Reach {
        Reach {
            from: DVec2::new(self.ends[0], self.ends[1]),
            to: DVec2::new(self.ends[3], self.ends[4]),
            range: CORRIDOR,
        }
    }

    /// The line's two parts in space once measured (the camera's local frame): up to the first surface in the way (all
    /// of it when the second point is seen), then past it (none when seen)
    #[must_use]
    pub fn parts(measure: &SightMeasure) -> [Option<[DVec3; 2]>; 2] {
        let (from, to) = measure.line;

        if measure.seen {
            return [Some([from, to]), None];
        }

        let stop = from.lerp(to, measure.fraction.clamp(0.0, 1.0));

        [Some([from, stop]), Some([stop, to])]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line 1000 m long stopped at a quarter of it
    const STOPPED: SightMeasure = SightMeasure {
        fraction: 0.25,
        metres: 1000.0,
        seen: false,
        altitudes: [101.7, 110.0],
        line: (DVec3::ZERO, DVec3::new(100.0, 0.0, 0.0)),
        settled: true,
    };

    /// `STOPPED` between two points of `view` (degrees, metres)
    fn stopped(view: &View, from: [f64; 3], to: [f64; 3]) -> SightMeasure {
        SightMeasure {
            altitudes: [from[2], to[2]],
            line: (view.geodetic(DVec3::from(from)), view.geodetic(DVec3::from(to))),
            ..STOPPED
        }
    }

    #[test]
    fn the_ends_take_eye_level_and_the_ground_when_the_page_gives_no_height() {
        let ends = LineOfSightEnds::from_json(r#"{"from": [6, 45], "to": [6.1, 45, 10]}"#).expect("ends");

        assert_eq!(ends.numbers(), Ok([6.0, 45.0, 1.7, 6.1, 45.0, 10.0]));
        assert!(
            LineOfSightEnds::from_json(r#"{"from": [6], "to": [6.1, 45]}"#)
                .expect("ends")
                .numbers()
                .is_err()
        );
        assert!(LineOfSightEnds::from_json(r#"{"from": [6, 45]}"#).is_err());
    }

    #[test]
    fn the_obstacle_is_placed_along_the_line_over_the_relief_there() {
        let view = Camera::new(6.0, 45.0, 12.0).view();
        let measure = stopped(&view, [6.0, 45.0, 101.7], [6.1, 45.0, 110.0]);
        let result = result(&measure, &view, |_, _| Some(100.0));
        let obstacle = result.obstacle.as_ref().expect("an obstacle");

        assert!(!result.visible);
        assert!((obstacle.lon_lat[0] - 6.025).abs() < 1e-9);
        assert!((obstacle.distance - 250.0).abs() < 1e-9);
        // The line 101.7 + (110 - 101.7) / 4 there, the ground at 100
        assert!((obstacle.height.expect("relief") - 3.775).abs() < 1e-9);
        assert_eq!(result.profile.len(), PROFILE);
        assert!((result.profile[PROFILE - 1].line - 110.0).abs() < 1e-9);
        assert!((result.profile[PROFILE - 1].distance - 1000.0).abs() < 1e-9);
    }

    #[test]
    fn a_line_on_the_globe_is_straight_in_space() {
        let mut camera = Camera::new(6.0, 45.0, 5.0);

        camera.globe = true;

        let view = camera.view();
        // 50 km along the meridian, 100 m above the ellipsoid at both ends
        let north = 45.0 + 50_000.0 / 111_319.491;
        let measure = SightMeasure {
            fraction: 0.5,
            ..stopped(&view, [6.0, 45.0, 100.0], [6.0, north, 100.0])
        };
        let result = result(&measure, &view, |_, _| Some(0.0));
        let height = result.obstacle.expect("an obstacle").height.expect("relief");

        // The sagitta of a chord on a sphere: 50 000² / (8 × 6 378 137) = 49 m
        assert!((height - (100.0 - 48.995)).abs() < 0.05, "{height}");
        assert!((result.profile[0].line - 100.0).abs() < 1e-3);
        assert!((result.profile[PROFILE - 1].line - 100.0).abs() < 1e-3);
    }

    #[test]
    fn a_line_across_the_antimeridian_stays_on_its_short_way() {
        // Fiji: 179.9° E to 179.9° W, a fifth of a degree
        let longitudes = std::cell::RefCell::new(Vec::new());
        let view = Camera::new(179.95, -17.0, 10.0).view();
        let measure = stopped(&view, [179.9, -17.0, 101.7], [-179.9, -17.0, 110.0]);
        let result = result(&measure, &view, |lon, _| {
            longitudes.borrow_mut().push(lon);

            Some(100.0)
        });
        let [lon, _] = result.obstacle.expect("an obstacle").lon_lat;

        assert!((lon - 179.95).abs() < 1e-9, "{lon}");
        // To a rounding error
        assert!(
            longitudes.borrow().iter().all(|lon| (lon - 180.0).abs() < 0.1 + 1e-9),
            "{longitudes:?}"
        );
    }

    #[test]
    fn a_point_seen_has_no_obstacle_and_no_relief_leaves_the_ground_out() {
        let seen = SightMeasure {
            fraction: f64::INFINITY,
            seen: true,
            ..STOPPED
        };
        let result = result(&seen, &Camera::new(6.0, 45.0, 12.0).view(), |_, _| None);
        let json = serde_json::to_string(&result).expect("JSON");

        assert!(result.visible && result.obstacle.is_none());
        assert!(!json.contains("ground") && !json.contains("obstacle"));
        assert!(json.contains(r#""altitudes":[101.7,110.0]"#));
    }

    #[test]
    fn the_lines_drawn_take_their_colors_and_width_or_the_defaults() {
        let rgb = |css: &str| match css {
            "#00ff00" => Some([0.0, 1.0, 0.0]),
            "#2f9e44" | "#e03131" => Some([0.5; 3]),
            _ => None,
        };
        let json = r##"[{"from": [6, 45, 3], "to": [6.1, 45], "visibleColor": "#00ff00", "width": 400},
            {"from": [6, 45], "to": [6.2, 45]}]"##;
        let lines = lines_from_json(json, rgb).expect("lines");

        assert_eq!(lines[0].ends, [6.0, 45.0, 3.0, 6.1, 45.0, 0.0]);
        assert_eq!(lines[0].colors, [[0.0, 1.0, 0.0], [0.5; 3]]);
        assert_eq!((lines[0].width, lines[1].width), (32.0, 3.0));
        assert!(lines_from_json(r#"[{"from": [6, 45], "to": [6, 46], "hiddenColor": "no"}]"#, rgb).is_err());
    }

    #[test]
    fn a_line_stopped_is_drawn_in_two_parts_and_a_line_seen_in_one() {
        let (from, to) = STOPPED.line;
        let [before, past] = SightLine::parts(&STOPPED);
        let seen = SightMeasure { seen: true, ..STOPPED };

        assert_eq!(before, Some([from, DVec3::new(25.0, 0.0, 0.0)]));
        assert_eq!(past, Some([DVec3::new(25.0, 0.0, 0.0), to]));
        assert_eq!(SightLine::parts(&seen), [Some([from, to]), None]);
    }

    #[test]
    fn the_middle_pixel_sees_along_the_line() {
        let view = isard_map::camera::Camera::new(0.0, 0.0, 17.0).view();
        let (from, to) = (DVec3::new(0.0, 0.0, 2.0), DVec3::new(300.0, 400.0, 2.0));
        let sight = super::view(&view, (from, to), 1.0).expect("a line");
        let project = |q: DVec3| {
            let c = sight.view_proj * q.extend(1.0);

            c.truncate() / c.w
        };

        // A point along the line: the middle of the view, its depth giving back its fraction
        let at = project(from.lerp(to, 0.4));

        assert!(at.x.abs() < 1e-9 && at.y.abs() < 1e-9);
        assert!((fraction(&sight, (from, to), f64::midpoint(at.z, 1.0)) - 0.4).abs() < 1e-6);
        // The end within the far plane, a point beside the line out of the view
        assert!(project(to).z < 1.0);
        assert!(project(from.lerp(to, 0.5) + DVec3::Z * 10.0).y > 1.0);
        // Straight up: a view still
        assert!(super::view(&view, (from, from + DVec3::Z * 50.0), 1.0).is_some());
        assert!(super::view(&view, (from, from), 1.0).is_none());
    }

    #[test]
    fn an_end_on_a_surface_is_seen() {
        // Nothing in the way, the end on the ground, a summit grazed three metres short of it on a kilometre; a hill
        // ten metres short
        assert!(sees(f64::INFINITY, 1000.0) && sees(0.997, 1000.0));
        assert!(!sees(0.99, 1000.0));
    }
}
