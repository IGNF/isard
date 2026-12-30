//! Viewshed: what can be seen from points. What the page sets (`ViewshedOptions`: the observers, each within its
//! range, all around or one way only, and the look of the result), read and checked here (`Settings`); the relief
//! loaded round the observers (`relief_tiles`); and a frame's passes declared as plain data (`Settings::frame`): where
//! each observer's eye stands in the camera's local frame, the views of its cube's faces, what is compared and the
//! colors. This crate draws nothing: `isard_graphic_engine::renderer::viewshed` runs the passes, on every backend; the
//! viewshed a map draws is `drawn::Viewshed`

pub mod drawn;

use glam::{DVec2, DVec3};
use isard_geodesy::crs::{longitude_near, mercator};
use isard_graphic_engine::renderer::outlines::Band;
use isard_graphic_engine::renderer::viewshed::{Coverage, Observed, Passes};
use isard_map::camera::View;
use isard_map::camera::cube::face_view;
pub use isard_map::camera::observer::{Cone, Eye, Observer};
use isard_map::camera::tiles::TileId;
use serde::Deserialize;
use serde_json::Value;

/// Observers at most
pub const OBSERVERS: usize = 16;
/// The color of what is seen, without one given
const VISIBLE: &str = "#2f9e44";
/// The color of what is hidden, without one given
const HIDDEN: &str = "#e03131";
/// CSS pixels across the cones' outline
const OUTLINE_WIDTH: f32 = 2.5;

/// What can be seen from a point (`GeoMap.setViewshed`); with several observers, the colors, the opacity, the cone's
/// color, the altitude and the volume are the first one's
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(isard_api, api(interface))]
pub struct ViewshedOptions {
    /// The observer
    #[cfg_attr(isard_api, api(required, ts = "LonLat"))]
    pub position: Vec<f64>,
    /// Metres above the ground (default 1.7, eye level)
    pub height: Option<f64>,
    /// Metres around the observer that are tinted (default 1000)
    pub range: Option<f64>,
    /// A CSS color for what is seen (default `#2f9e44`)
    pub visible_color: Option<String>,
    /// A CSS color for what is hidden (default `#e03131`)
    pub hidden_color: Option<String>,
    /// How strongly the colors tint the scene, multiplied into it so that its textures and shading stay, 0-1 (default
    /// 0.7)
    pub opacity: Option<f64>,
    /// A CSS color for the cone drawn in 3D (one way only): its fan through the axis, at the eye's height and tilted
    /// with it, from the eye to the range; solid where nothing hides it, faint behind the scene; none by default
    pub cone_color: Option<String>,
    /// To look one way only (a camera, a lookout), degrees clockwise from north; all around without it
    pub direction: Option<f64>,
    /// Degrees above the horizon the cone looks, negative below (default 0)
    pub tilt: Option<f64>,
    /// Angle of view across, degrees (default 60)
    pub fov: Option<f64>,
    /// Angle of view up and down, degrees (default 40)
    pub vertical_fov: Option<f64>,
    /// A coverage at this altitude (metres above the sea, as the relief's altitudes) in place of the scene's tint: the
    /// plane at that altitude (the shell round the globe) tinted where an observer sees it and where one reaches it
    /// hidden by the relief, the buildings or the 3D Tiles (a radar's coverage of an aircraft flying there; the
    /// elevation limits by `tilt` and `verticalFov`, the azimuth's by `direction` and `fov`), left out under the relief
    pub altitude: Option<f64>,
    /// The space within reach drawn in 3D as a haze, up to the scene (default false): what an observer sees of it in
    /// `visibleColor`, what the relief, the buildings or the 3D Tiles hide in `hiddenColor`, fainter, the surfaces
    /// tinted as without it (a radar's coverage volume; the limits in elevation by `tilt` and `verticalFov`, in azimuth
    /// by `direction` and `fov`)
    pub volume: Option<bool>,
}

/// What the page set, checked: the observers and the look of the result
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
    /// A coverage at this altitude (metres above the sea, `isard_map::map::Map::sea_level`) in place of the surfaces'
    /// tint: the plane at that altitude (the shell round the globe) tinted where the observers see it and where they
    /// reach it hidden (a radar's coverage of an aircraft flying there), left out under the relief
    pub altitude: Option<f64>,
    /// The space the observers reach drawn as a haze, up to the scene: what they see of it in the visible color, what
    /// the relief, the buildings or the 3D Tiles hide in the hidden one (a radar's coverage volume)
    pub volume: bool,
}

/// One observer of the page's `given`, checked: an object with its position as `[longitude, latitude]`; `which` names
/// it in the message
fn observer_options(given: &Value, which: &str) -> Result<ViewshedOptions, String> {
    if !given.is_object() {
        return Err(format!(
            "isard: setViewshed takes an observer, {{ position: [longitude, latitude] }}, or an array of them; its \
             {which} is {given}"
        ));
    }

    let position = given.get("position");
    let degrees: Vec<f64> = position
        .and_then(Value::as_array)
        .map(|numbers| numbers.iter().take(2).filter_map(Value::as_f64).collect())
        .unwrap_or_default();

    if degrees.len() < 2 || degrees[1].abs() > 90.0 {
        let shown = position.map_or_else(|| "undefined".to_owned(), Value::to_string);

        return Err(format!(
            "isard: setViewshed's {which} needs its position as [longitude, latitude] in degrees, not {shown}"
        ));
    }

    serde_json::from_value(given.clone()).map_err(|e| format!("isard: setViewshed's {which}: {e}"))
}

impl Settings {
    /// What the page gave `setViewshed`, read: one observer (`ViewshedOptions`) or a list of them, `OBSERVERS` at
    /// most, none for an empty list; the numbers kept within what can be drawn, the colors read by `rgb` (a CSS
    /// color's red, green and blue, None when it is not one: the engine's reader)
    ///
    /// # Errors
    ///
    /// When an observer is not an object with its position as `[longitude, latitude]` in degrees (`{ lng, lat }`, a
    /// bare `[lon, lat]`), or a color is not a CSS color
    pub fn from_json(json: &str, rgb: impl Fn(&str) -> Option<[f32; 3]>) -> Result<Self, String> {
        let given: Value = serde_json::from_str(json).map_err(|e| format!("isard: setViewshed: {e}"))?;
        // A list of observers; a list of numbers is a bare position, refused as one observer
        let list = match given {
            Value::Array(list) if list.is_empty() || !list.iter().all(Value::is_number) => list,
            one => vec![one],
        };
        let options = list
            .iter()
            .enumerate()
            .map(|(rank, observer)| {
                let which = if list.len() > 1 {
                    format!("observer {rank}")
                } else {
                    "observer".to_owned()
                };

                observer_options(observer, &which)
            })
            .collect::<Result<Vec<ViewshedOptions>, String>>()?;
        let color = |css: &str| rgb(css).ok_or_else(|| format!("isard: setViewshed: `{css}` is not a CSS color"));
        let look = options.first();
        let of_look = |read: fn(&ViewshedOptions) -> Option<&str>| look.and_then(read);

        Ok(Self {
            observers: options.iter().take(OBSERVERS).map(observer).collect(),
            visible: color(of_look(|o| o.visible_color.as_deref()).unwrap_or(VISIBLE))?,
            hidden: color(of_look(|o| o.hidden_color.as_deref()).unwrap_or(HIDDEN))?,
            opacity: look.and_then(|o| o.opacity).unwrap_or(0.7).clamp(0.0, 1.0) as f32,
            outline: of_look(|o| o.cone_color.as_deref()).map(color).transpose()?,
            altitude: look.and_then(|o| o.altitude).filter(|altitude| altitude.is_finite()),
            volume: look.and_then(|o| o.volume).unwrap_or(false),
        })
    }

    /// A frame's passes seen from `view`: each observer's eye over the relief (`ground`: its altitude under a point,
    /// longitude and latitude in degrees, 0 without), the views of its cube's faces, what is compared and the colors.
    /// `sea` is where the relief draws the sea level under a point (`isard_map::map::Map::sea_level`) and
    /// `exaggeration` the relief's (None: the map has none), which raise a coverage's altitude as they do the relief's
    /// altitudes; `pixel_ratio` device pixels a CSS pixel, for the outline's width
    #[must_use]
    pub fn frame(
        &self,
        view: &View,
        mut ground: impl FnMut(f64, f64) -> f64,
        (sea, exaggeration): (impl Fn(f64, f64) -> f64, Option<f64>),
        pixel_ratio: f32,
    ) -> Frame {
        let eyes: Vec<Eye> = self
            .observers
            .iter()
            .map(|observer| observer.eye(view, ground(observer.position.x, observer.position.y)))
            .collect();
        let faces: Vec<[View; 6]> = eyes
            .iter()
            .map(|eye| std::array::from_fn(|face| face_view(view, eye.eye, face as u32, eye.near, eye.far)))
            .collect();
        let cones: Vec<Option<Cone>> = self
            .observers
            .iter()
            .map(|observer| observer.cone.map(|cone| cone.seen_in(view, observer.position)))
            .collect();
        let observers = cones
            .iter()
            .zip(&eyes)
            .zip(&faces)
            .map(|((cone, eye), faces)| Observed {
                eye: eye.eye,
                range: eye.range,
                planes: (eye.near, eye.far),
                per_metre: eye.per_metre,
                faces: faces.each_ref().map(|face| face.view_proj),
                cone: cone.map(|cone| (cone.axes(), cone.tangents())),
            })
            .collect();
        let outline = self.outline.and_then(|color| {
            let mut segments = Vec::new();

            for (cone, eye) in cones.iter().zip(&eyes) {
                if let Some(cone) = cone {
                    cone.outline(eye.eye, eye.range, &mut segments);
                }
            }

            (!segments.is_empty()).then_some(Band {
                segments,
                color,
                width: OUTLINE_WIDTH * pixel_ratio,
            })
        });

        Frame {
            passes: Passes {
                observers,
                inverse: view.inverse,
                flat: exaggeration.is_none() && view.globe.factor <= 0.0,
                coverage: coverage(
                    view,
                    // At the first observer: within a reach the sea level varies by a metre or two
                    self.altitude.zip(self.observers.first()).map(|(altitude, observer)| {
                        altitude * exaggeration.unwrap_or(1.0) + sea(observer.position.x, observer.position.y)
                    }),
                ),
                volume: self.volume,
                visible: self.visible,
                hidden: self.hidden,
                opacity: self.opacity,
            },
            faces,
            outline,
        }
    }
}

/// A frame of the viewshed, declared: nothing here is the GPU's
pub struct Frame {
    /// The passes as the renderer takes them (`renderer::viewshed::Viewshed::prepare`)
    pub passes: Passes,
    /// The views the solid scene's depth is drawn from, six an observer: the faces of its cube
    pub faces: Vec<[View; 6]>,
    /// The cones' edges drawn in 3D with the outlines, if they are
    pub outline: Option<Band>,
}

/// One observer of the page as the engine keeps it, its numbers within what can be drawn
fn observer(options: &ViewshedOptions) -> Observer {
    let finite = |value: Option<f64>, default: f64| value.filter(|v| v.is_finite()).unwrap_or(default);

    Observer {
        position: DVec2::new(options.position[0], options.position[1].clamp(-85.0, 85.0)),
        height: finite(options.height, 1.7).clamp(0.0, 10_000.0),
        range: finite(options.range, 1000.0).clamp(1.0, 100_000.0),
        cone: options
            .direction
            .filter(|heading| heading.is_finite())
            .map(|heading| Cone {
                heading,
                tilt: finite(options.tilt, 0.0).clamp(-89.0, 89.0),
                across: finite(options.fov, 60.0).clamp(1.0, 179.0),
                up: finite(options.vertical_fov, 40.0).clamp(1.0, 179.0),
            }),
    }
}

/// What the observers' sight is compared on, in the local frame of `view`: the scene's surfaces, or with an `altitude`
/// (metres, as the relief is drawn) the plane at it, the shell round the globe
fn coverage(view: &View, altitude: Option<f64>) -> Coverage {
    let Some(altitude) = altitude else {
        return Coverage::Surfaces;
    };
    let center = isard_geodesy::crs::lon_lat(view.center);
    let at = view.geodetic(DVec3::new(center.x, center.y, altitude));

    if view.globe.factor > 0.0 {
        let sphere = view.sphere_center();

        Coverage::Shell(sphere, (at - sphere).length())
    } else {
        Coverage::Plane(at.z)
    }
}

/// Tiles of the relief's mesh round the observers at most (the finest levels left out past it)
pub const RELIEF_TILES: usize = 384;
/// Levels the relief's mesh round the observers goes past its elevation tiles' (each a 16 × 16 grid over 256 × 256
/// samples: 4 levels to draw them all)
const PAST_ELEVATION: u8 = 2;

/// What the relief round observers covers: the ground within `range` metres of a point (an observer: `from` and `to`
/// the same) or of a segment (a line of sight), their longitudes and latitudes in degrees
#[derive(Clone, Copy, Debug)]
pub struct Reach {
    /// Where it starts
    pub from: DVec2,
    /// Where it ends
    pub to: DVec2,
    /// Metres round it
    pub range: f64,
}

impl From<&Observer> for Reach {
    fn from(observer: &Observer) -> Self {
        Self {
            from: observer.position,
            to: observer.position,
            range: observer.range,
        }
    }
}

/// Whether the segment `a`–`b` crosses the box `min`–`max` (clipped to it: Liang and Barsky)
fn crosses(a: DVec2, b: DVec2, min: DVec2, max: DVec2) -> bool {
    let d = b - a;
    let (mut enter, mut leave) = (0.0_f64, 1.0_f64);

    for (p, q) in [
        (-d.x, a.x - min.x),
        (d.x, max.x - a.x),
        (-d.y, a.y - min.y),
        (d.y, max.y - a.y),
    ] {
        if p.abs() <= f64::MIN_POSITIVE {
            // Parallel to that side: outside it, never in
            if q < 0.0 {
                return false;
            }
        } else if p < 0.0 {
            enter = enter.max(q / p);
        } else {
            leave = leave.min(q / p);
        }
    }

    enter <= leave
}

/// Distance from the segment `a`–`b` to the box `min`–`max`, 0 where they cross: apart, the nearest points are an end
/// of the segment or a corner of the box
fn segment_to_box(a: DVec2, b: DVec2, min: DVec2, max: DVec2) -> f64 {
    if crosses(a, b, min, max) {
        return 0.0;
    }

    let to_box = |p: DVec2| (min - p).max(p - max).max(DVec2::ZERO).length();
    let d = b - a;
    let to_segment = |p: DVec2| {
        let t = if d.length_squared() > 0.0 {
            ((p - a).dot(d) / d.length_squared()).clamp(0.0, 1.0)
        } else {
            0.0
        };

        (a + d * t - p).length()
    };

    [
        to_box(a),
        to_box(b),
        to_segment(min),
        to_segment(max),
        to_segment(DVec2::new(min.x, max.y)),
        to_segment(DVec2::new(max.x, min.y)),
    ]
    .into_iter()
    .fold(f64::INFINITY, f64::min)
}

/// A reach on the Mercator plane, for `relief_tiles`
struct MercatorReach {
    /// The ends of its line (the same for a point), in Mercator units
    from: DVec2,
    to: DVec2,
    /// Metres in a Mercator unit there
    metres_per_unit: f64,
    /// How far round the line (metres)
    range: f64,
    /// The finest level of the relief's mesh there
    finest_level: u8,
}

/// Where a reach falls on the Mercator plane: once in each copy of the world it goes into, its tiles being the world's
/// (x in [0, 1])
fn mercator_reaches(reach: Reach, circumference: f64, max_z: u8) -> impl Iterator<Item = MercatorReach> {
    let from = mercator(reach.from.x, reach.from.y);
    // The short way round, past the world's edge for a line across the antimeridian
    let to = mercator(longitude_near(reach.to.x, reach.from.x), reach.to.y);
    // At the middle of a line
    let metres_per_unit = circumference * f64::midpoint(reach.from.y, reach.to.y).to_radians().cos();
    // A line's mesh as fine as its heights only: its probe needs no finer, and a long line would take all the tiles
    let finest_level = if reach.from == reach.to {
        max_z.saturating_add(PAST_ELEVATION)
    } else {
        max_z
    };
    // At most the whole world: a parallel's length goes to 0 at the poles
    let margin = (reach.range / metres_per_unit).clamp(0.0, 1.0);
    let (west, east) = (from.x.min(to.x) - margin, from.x.max(to.x) + margin);

    (west.floor() as i32..=east.floor() as i32).map(move |world| {
        let copy = DVec2::X * f64::from(world);

        MercatorReach {
            from: from - copy,
            to: to - copy,
            metres_per_unit,
            range: reach.range,
            finest_level,
        }
    })
}

/// The relief round observers and lines of sight, loaded whatever the view shows (an observer may be off screen), for
/// their cubes and probes to draw. First the tiles of its mesh within their reaches, `RELIEF_TILES` at most, coarse
/// levels first. They are finer near an observer or a line: a tile is split while one is within the tile's width of it,
/// down to `PAST_ELEVATION` levels past the elevation's `max_z` round a point, to `max_z` along a line. Then the
/// elevation tiles their heights come from (at most `max_z`). On a body of `circumference` metres
#[must_use]
pub fn relief_tiles(
    reaches: impl IntoIterator<Item = Reach>,
    circumference: f64,
    max_z: u8,
) -> (Vec<TileId>, Vec<TileId>) {
    let reaches: Vec<MercatorReach> = reaches
        .into_iter()
        .flat_map(|reach| mercator_reaches(reach, circumference, max_z))
        .collect();
    let mut mesh = Vec::new();
    // Level by level: coarse levels first, the finest left out past `RELIEF_TILES`
    let mut level = vec![TileId::new(0, 0, 0)];

    while !level.is_empty() {
        let mut next = Vec::new();

        for (i, &tile) in level.iter().enumerate() {
            let (min, max) = tile.bounds();
            // Within a reach; within the tile's width of one (metres from it to the tile's nearest point)
            let (mut within, mut near) = (false, false);

            for reach in &reaches {
                let metres = segment_to_box(reach.from, reach.to, min, max) * reach.metres_per_unit;
                let tile_width = (max.x - min.x) * reach.metres_per_unit;

                within |= metres <= reach.range;
                near |= metres <= reach.range && metres < tile_width && tile.z < reach.finest_level;
            }

            if !within {
                continue;
            }
            // + 3: a tile split is replaced by four
            if near && mesh.len() + next.len() + (level.len() - i) + 3 <= RELIEF_TILES {
                next.extend(tile.children());
            } else {
                mesh.push(tile);
            }
        }
        level = next;
    }

    let heights: std::collections::HashSet<TileId> = mesh.iter().map(|&t| t.at_most(max_z)).collect();

    (mesh, heights.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A CSS color of the tests: `#rrggbb` only
    fn rgb(css: &str) -> Option<[f32; 3]> {
        let hex = u32::from_str_radix(css.strip_prefix('#')?, 16).ok()?;

        Some([16, 8, 0].map(|shift| ((hex >> shift) & 0xff) as f32 / 255.0))
    }

    #[test]
    fn observers_read_from_the_pages_object_with_their_defaults() {
        let json = r##"[
            { "position": [2, 48], "range": 500, "direction": 90, "tilt": 10, "hiddenColor": "#ff0000",
              "height": null },
            { "position": [3, 47], "height": 2, "range": 100, "visibleColor": "#0000ff" }
        ]"##;
        let s = Settings::from_json(json, rgb).expect("two observers");

        assert_eq!(s.observers.len(), 2);
        assert!((s.observers[0].height - 1.7).abs() < 1e-12);
        assert!(s.observers[0].cone.is_some() && s.observers[1].cone.is_none());
        assert_eq!(
            s.observers[0].cone.map(|cone| (cone.across, cone.up)),
            Some((60.0, 40.0))
        );
        // The look is the first observer's
        assert_eq!(s.hidden, [1.0, 0.0, 0.0]);
        assert_eq!(s.visible, rgb(VISIBLE).unwrap_or_default());
        assert!((s.opacity - 0.7).abs() < 1e-6 && s.outline.is_none() && !s.volume);
    }

    #[test]
    fn one_observer_alone_and_none_for_an_empty_list() {
        let one = Settings::from_json(r#"{ "position": [6, 45], "altitude": 2500, "volume": true }"#, rgb);
        let none = Settings::from_json("[]", rgb);

        assert_eq!(
            one.as_ref().map(|s| (s.observers.len(), s.altitude, s.volume)),
            Ok((1, Some(2500.0), true))
        );
        assert_eq!(none.map(|s| s.observers.len()), Ok(0));
    }

    #[test]
    fn an_observer_without_its_position_as_longitude_and_latitude_is_refused_with_what_is_expected() {
        let refused = |json: &str| Settings::from_json(json, rgb).expect_err("refused");

        for json in [
            r#"{ "lng": 6, "lat": 45 }"#,
            r#"{ "position": { "lng": 6, "lat": 45 } }"#,
            r#"{ "position": [6] }"#,
            r#"{ "position": [6, 95] }"#,
            "[6, 45]",
        ] {
            assert!(refused(json).contains("[longitude, latitude]"), "{json}");
        }
        assert!(refused(r#"[{ "position": [6, 45] }, {}]"#).contains("observer 1 "));
        assert!(refused(r#"{ "position": [6, 45], "visibleColor": "grass" }"#).contains("not a CSS color"));
    }

    #[test]
    fn a_frame_declares_six_faces_an_observer_its_coverage_and_its_cones_outline() {
        let json = r##"[
            { "position": [2.35, 48.85], "direction": 90, "coneColor": "#ffffff", "altitude": 300 },
            { "position": [2.36, 48.85] }
        ]"##;
        let settings = Settings::from_json(json, rgb).expect("two observers");
        let view = isard_map::camera::Camera::new(2.35, 48.85, 14.0).view();
        let frame = settings.frame(&view, |_, _| 0.0, (|_, _| 0.0, None), 2.0);

        assert_eq!(frame.faces.len(), 2);
        assert_eq!(frame.passes.observers.len(), 2);
        assert!(frame.passes.flat && !frame.passes.volume);
        assert!(matches!(frame.passes.coverage, Coverage::Plane(height) if height > 0.0));
        assert!(frame.passes.observers[0].cone.is_some() && frame.passes.observers[1].cone.is_none());
        assert_eq!(frame.passes.observers[0].faces[2], frame.faces[0][2].view_proj);
        assert_eq!(frame.outline.map(|band| band.width), Some(5.0));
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
    fn a_coverage_stands_above_the_sea_where_the_relief_draws_it() {
        let settings =
            Settings::from_json(r#"{ "position": [2.35, 48.85], "altitude": 3000 }"#, rgb).expect("an observer");
        let view = isard_map::camera::Camera::new(2.35, 48.85, 14.0).view();
        // RAF20's height in Paris, 43.8 m (PROJ's fr_ign_RAF20.tif), on a relief drawn at twice its height
        let height = |sea: f64| match settings
            .frame(&view, |_, _| 0.0, (|_, _| sea, Some(2.0)), 1.0)
            .passes
            .coverage
        {
            Coverage::Plane(z) => z,
            _ => panic!("a plane"),
        };
        let at = |metres: f64| view.geodetic(DVec3::new(2.35, 48.85, metres)).z;

        assert!((height(0.0) - at(6000.0)).abs() < 1e-6);
        assert!((height(2.0 * 43.8) - at(6087.6)).abs() < 1e-6);
    }

    #[test]
    fn the_relief_across_the_antimeridian_is_loaded_on_both_sides() {
        let near = |lon: f64| Reach {
            from: DVec2::new(lon, -17.0),
            to: DVec2::new(lon, -17.0),
            range: 5000.0,
        };
        let line = Reach {
            from: DVec2::new(179.99, -17.0),
            to: DVec2::new(-179.99, -17.0),
            range: 100.0,
        };

        for reach in [near(179.99), near(-179.99), line] {
            let (tiles, _) = relief_tiles([reach], 40_075_016.7, 10);
            let sides = |east: bool| {
                tiles.iter().any(|t| {
                    let (min, max) = t.bounds();

                    if east { min.x <= 0.0 } else { max.x >= 1.0 }
                })
            };

            assert!(sides(true) && sides(false), "{reach:?}");
            // A line goes the short way: none of its tiles at Greenwich
            assert!(!tiles.iter().any(|t| {
                let (min, max) = t.bounds();

                min.x <= 0.5 && 0.5 <= max.x
            }));
        }
    }

    #[test]
    fn the_relief_round_an_observer_is_finer_near_it_and_covers_its_range() {
        let circumference = 40_075_016.7;
        let (tiles, heights) = relief_tiles([Reach::from(&radar(40_000.0))], circumference, 15);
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
        let (tiles, _) = relief_tiles([&radar(40_000.0), &radar(5_000.0)].map(Reach::from), 40_075_016.7, 15);
        let overlap = tiles.iter().any(|a| {
            tiles
                .iter()
                .any(|b| a != b && a.z < b.z && (b.x >> (b.z - a.z)) == a.x && (b.y >> (b.z - a.z)) == a.y)
        });

        assert!(!overlap);
    }

    #[test]
    fn a_segment_is_as_far_from_a_box_as_its_nearest_point() {
        let (min, max) = (DVec2::ZERO, DVec2::ONE);

        // Across, ending inside, past a corner, along a side
        assert!(segment_to_box(DVec2::new(-1.0, 0.5), DVec2::new(2.0, 0.5), min, max).abs() < 1e-12);
        assert!(segment_to_box(DVec2::new(0.5, 0.5), DVec2::new(3.0, 3.0), min, max).abs() < 1e-12);
        assert!((segment_to_box(DVec2::new(2.0, 1.0), DVec2::new(1.0, 2.0), min, max) - 0.5_f64.sqrt()).abs() < 1e-12);
        assert!((segment_to_box(DVec2::new(-1.0, 2.0), DVec2::new(3.0, 2.0), min, max) - 1.0).abs() < 1e-12);
        // A point
        assert!((segment_to_box(DVec2::new(3.0, 0.5), DVec2::new(3.0, 0.5), min, max) - 2.0).abs() < 1e-12);
    }

    #[test]
    fn the_relief_along_a_line_of_sight_is_fine_all_along_it() {
        let circumference = 40_075_016.7;
        // From the Aiguille du Midi to Courmayeur, 13 km
        let (from, to) = (DVec2::new(6.8873, 45.8786), DVec2::new(6.9681, 45.7915));
        let (tiles, _) = relief_tiles([Reach { from, to, range: 100.0 }], circumference, 15);
        let holding = |at: DVec2| {
            let m = mercator(at.x, at.y);

            tiles.iter().find(|t| {
                let (min, max) = t.bounds();

                (min.x..max.x).contains(&m.x) && (min.y..max.y).contains(&m.y)
            })
        };

        assert!(tiles.len() <= RELIEF_TILES);
        // Its ends and its middle at the elevation's level or finer, 5 km aside nothing
        assert!(
            [from, to, (from + to) / 2.0]
                .into_iter()
                .all(|at| holding(at).is_some_and(|t| t.z >= 15))
        );
        assert!(holding((from + to) / 2.0 + DVec2::new(0.07, 0.0)).is_none());
    }
}
