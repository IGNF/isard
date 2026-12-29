//! The clipping volume (`map.setClipVolume`): a box, a cylinder or a prism on a polygon set on the map (its foot's
//! position, its size in metres) outside which, or inside which, the 3D layers are cut (the models, the 3D Tiles and
//! their splats, the extrusions, the point clouds: `Material::clipped`, `compute::Kernel::clipped`); the ground and the
//! flat layers stay whole. The page's object (`ClipVolume`) is placed once (`ClipVolume::placed`: its foot's center,
//! its sizes, its section's color); each frame the placed volume goes into the view's uniforms in the local frame
//! (`Clip`, `PlacedVolume::in_view`), where every 3D layer's fragments test it (`clipped` in `view.wgsl`; a point
//! cloud's vertices): the camera's pass, the sun's shadows and the picking pass cut alike, what measures the scene as
//! it stands (a probe, a viewshed) not. The faces seen from behind through the cut, the inside of closed meshes, are
//! filled with the sections' color. Every backend draws it the same way.

pub mod handles;

use glam::{DVec2, DVec3};
use isard_geodesy::crs::longitude_near;
use isard_graphic_engine::renderer::view::{Clip, NO_CLIP};
use isard_map::camera::View;
use isard_map::ground::AltitudeReference;
use serde::Deserialize;

/// The vertices a polygon keeps at most (`view.wgsl`'s `clip`)
pub const POLYGON: usize = 16;

/// What of the scene the volume cuts, as `view.wgsl` reads it (`clip[0].w`; 0 without a volume)
const CUT_OUTSIDE: f32 = 1.0;
const CUT_INSIDE: f32 = 2.0;
/// The volume's shape, as `view.wgsl` reads it (`clip[5].x`)
const BOX: f32 = 0.0;
const CYLINDER: f32 = 1.0;
const PRISM: f32 = 2.0;

/// The color of the faces the cut opens by default: plaster, as a section on a plan
const SECTION: &str = "#d9cfc1";

/// A volume cutting the map's 3D layers (`GeoMap.setClipVolume`): a box, a cylinder or a prism on a polygon. The
/// models, the 3D Tiles, the extrusions and the point clouds are cut; the ground and the flat layers stay whole. What
/// lies inside it is cut, all around it stays (a cutaway, to look into a building or under the ground), or what lies
/// outside it (a BIM viewer's section box); the faces the cut opens filled, as a section on a plan.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(tag = "shape", rename_all = "lowercase")]
#[cfg_attr(isard_api, api(union, tag = "shape", rename_all = "lowercase"))]
pub enum ClipVolume {
    /// A box
    Box(ClipBox),
    /// A cylinder standing up
    Cylinder(ClipCylinder),
    /// A prism standing on a polygon
    Polygon(ClipPolygon),
}

/// What a clipping volume cuts
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(isard_api, api(rename_all = "lowercase"))]
pub enum Cut {
    /// What lies inside the volume
    #[default]
    Inside,
    /// What lies outside it
    Outside,
}

/// What every clipping volume has (`ClipVolume`)
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(isard_api, api(interface))]
pub struct ClipVolumeBase {
    /// Metres of its foot above the ground (or above the sea, `altitudeReference: 'sea'`); 0 by default
    pub altitude: Option<f64>,
    /// What the altitude is above: `'ground'` (the relief, the default), `'sea'` (the geoid, as the relief's
    /// altitudes) or `'ellipsoid'` (a GNSS height)
    pub altitude_reference: Option<AltitudeReference>,
    /// Metres up from its foot
    pub height: f64,
    /// What is cut: `'inside'` (the default) what lies inside the volume, `'outside'` what lies outside it
    pub cut: Option<Cut>,
    /// A CSS color for the faces the cut opens, the inside of walls and floors (default `#d9cfc1`); `null` leaves
    /// them open
    #[serde(default, deserialize_with = "null_or_text")]
    #[cfg_attr(isard_api, api(ts = "string | null"))]
    pub section_color: Option<SectionColor>,
    /// Handles on the volume to size and move it with the pointer: a disc on each of a box's faces, on a cylinder's
    /// rim, on each of a polygon's vertices, on the top and the bottom, and one at its middle to move it; the map
    /// tells each change by `'clipvolume'`. None by default. The page's: the engine does not read it
    pub handles: Option<bool>,
}

/// The color of the faces a cut opens, where the page says one
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SectionColor {
    /// `null`: the faces left open
    Open,
    /// A CSS color
    Css(String),
}

/// A section's color read from the page's object when it has the field: `null` leaves the faces open, a text is their
/// CSS color. A field left out never comes here (serde's default: None, the default color)
fn null_or_text<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<SectionColor>, D::Error> {
    let color = Option::<String>::deserialize(deserializer)?;

    Ok(Some(color.map_or(SectionColor::Open, SectionColor::Css)))
}

/// A box: its foot's center, its size, its heading
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[cfg_attr(isard_api, api(interface))]
pub struct ClipBox {
    /// What every volume has
    #[serde(flatten)]
    #[cfg_attr(isard_api, api(flatten))]
    pub base: ClipVolumeBase,
    /// The center of its foot
    #[cfg_attr(isard_api, api(ts = "LonLat"))]
    pub position: [f64; 2],
    /// Metres across its heading
    pub width: f64,
    /// Metres along its heading
    pub length: f64,
    /// Degrees clockwise from north of its length; 0 by default
    pub heading: Option<f64>,
}

/// A cylinder standing up: its foot's center, its radius
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[cfg_attr(isard_api, api(interface))]
pub struct ClipCylinder {
    /// What every volume has
    #[serde(flatten)]
    #[cfg_attr(isard_api, api(flatten))]
    pub base: ClipVolumeBase,
    /// The center of its foot
    #[cfg_attr(isard_api, api(ts = "LonLat"))]
    pub position: [f64; 2],
    /// Metres
    pub radius: f64,
}

/// A prism standing on a polygon: a building's outline, a plot
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[cfg_attr(isard_api, api(interface))]
pub struct ClipPolygon {
    /// What every volume has
    #[serde(flatten)]
    #[cfg_attr(isard_api, api(flatten))]
    pub base: ClipVolumeBase,
    /// Its vertices, 3 to 16, open (its last not repeating its first)
    #[cfg_attr(isard_api, api(required, ts = "LonLat[]"))]
    pub polygon: Vec<[f64; 2]>,
}

/// What a placed volume is, across and along its heading
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// Half its width and length
    Box(DVec2),
    /// Its radius
    Cylinder {
        /// Metres
        radius: f64,
    },
    /// Its vertices east and north of its foot's center (metres)
    Polygon(Vec<DVec2>),
}

/// A clipping volume placed on the map: what the engine keeps of the page's `ClipVolume`
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedVolume {
    /// Longitude, latitude (degrees) of its foot's center, the foot's altitude (metres)
    pub foot: DVec3,
    /// What its altitude is above
    pub reference: AltitudeReference,
    /// Metres up
    pub height: f64,
    /// Radians clockwise from north of a box's length
    pub heading: f64,
    /// Its shape
    pub shape: Shape,
    /// What is inside cut (else what is outside)
    pub inside: bool,
    /// The sections' color (RGB 0-1), or none: the cut left open
    pub section: Option<[f32; 3]>,
}

impl ClipVolume {
    /// The page's object read (`setClipVolume`'s)
    ///
    /// # Errors
    ///
    /// When `json` is not a clipping volume: no `shape` among `box`, `cylinder` and `polygon`, a size missing, a
    /// polygon of fewer than 3 vertices or more than `POLYGON`
    pub fn from_json(json: &str) -> Result<Self, String> {
        let mut volume: Self = serde_json::from_str(json).map_err(|e| format!("clip volume: {e}"))?;

        // A size given below 0 is a length all the same: read here once, for the cut and its handles alike
        match &mut volume {
            Self::Box(volume) => {
                volume.base.height = volume.base.height.abs();
                volume.width = volume.width.abs();
                volume.length = volume.length.abs();
            }
            Self::Cylinder(volume) => {
                volume.base.height = volume.base.height.abs();
                volume.radius = volume.radius.abs();
            }
            Self::Polygon(volume) => {
                volume.base.height = volume.base.height.abs();

                let vertices = volume.polygon.len();

                if !(3..=POLYGON).contains(&vertices) {
                    return Err(format!(
                        "clip volume: a polygon has 3 to {POLYGON} vertices, not {vertices}"
                    ));
                }
            }
        }

        Ok(volume)
    }

    fn base(&self) -> &ClipVolumeBase {
        match self {
            Self::Box(volume) => &volume.base,
            Self::Cylinder(volume) => &volume.base,
            Self::Polygon(volume) => &volume.base,
        }
    }

    /// Its foot's center (degrees): a box's or a cylinder's position, the mean of a polygon's vertices
    #[must_use]
    pub fn center(&self) -> DVec2 {
        match self {
            Self::Box(ClipBox { position, .. }) | Self::Cylinder(ClipCylinder { position, .. }) => {
                DVec2::from_array(*position)
            }
            Self::Polygon(ClipPolygon { polygon, .. }) => {
                let first = polygon.first().map_or(0.0, |vertex| vertex[0]);
                // Beside the antimeridian, on the first vertex's side
                let sum: DVec2 = polygon
                    .iter()
                    .map(|&[lon, lat]| DVec2::new(longitude_near(lon, first), lat))
                    .sum();

                sum / polygon.len().max(1) as f64
            }
        }
    }

    /// The volume placed on a body of `radius` metres (a polygon's vertices from degrees to metres east and north
    /// of its center, `POLYGON` at most); `rgb` reads a CSS color (RGB 0-1; None for a
    /// text that is not one: the faces left open)
    #[must_use]
    pub fn placed(&self, radius: f64, rgb: impl Fn(&str) -> Option<[f32; 3]>) -> PlacedVolume {
        let base = self.base();
        let center = self.center();
        // Metres a degree of longitude and of latitude at the center
        let across = (radius * center.y.to_radians().cos()).to_radians();
        let along = radius.to_radians();
        let (shape, heading) = match self {
            Self::Box(volume) => (
                Shape::Box(DVec2::new(volume.width, volume.length) / 2.0),
                volume.heading.unwrap_or(0.0).to_radians(),
            ),
            Self::Cylinder(volume) => (Shape::Cylinder { radius: volume.radius }, 0.0),
            // A polygon's vertices are east and north: no heading
            Self::Polygon(volume) => (
                Shape::Polygon(
                    volume
                        .polygon
                        .iter()
                        .take(POLYGON)
                        .map(|vertex| from_center(*vertex, center) * DVec2::new(across, along))
                        .collect(),
                ),
                0.0,
            ),
        };

        PlacedVolume {
            foot: center.extend(base.altitude.unwrap_or(0.0)),
            reference: base.altitude_reference.unwrap_or_default(),
            height: base.height,
            heading,
            shape,
            inside: base.cut.unwrap_or_default() == Cut::Inside,
            section: match &base.section_color {
                None => rgb(SECTION),
                Some(SectionColor::Open) => None,
                Some(SectionColor::Css(color)) => rgb(color),
            },
        }
    }
}

/// A polygon's vertex from its center (degrees of longitude and latitude), the short way round
fn from_center([lon, lat]: [f64; 2], center: DVec2) -> DVec2 {
    DVec2::new(longitude_near(lon, center.x), lat) - center
}

impl PlacedVolume {
    /// The volume in `view`'s local frame, `ground` the altitude its own is counted from at its foot: the relief's,
    /// the sea level's as the relief draws it, or the ellipsoid's (metres)
    #[must_use]
    pub fn in_view(&self, view: &View, ground: f64) -> Clip {
        let center = DVec3::new(self.foot.x, self.foot.y, self.foot.z + self.height / 2.0 + ground);
        // Its east, north and up axes in the local frame, scaled to its pixels per metre
        let frame = view.enu_matrix(center);
        let (e, n, u) = (
            frame.x_axis.truncate(),
            frame.y_axis.truncate(),
            frame.z_axis.truncate(),
        );
        let (sin, cos) = self.heading.sin_cos();
        // Across and along its heading, up
        let axes = [e * cos - n * sin, e * sin + n * cos, u];
        let scale = e.length();
        let at = frame.w_axis.truncate();
        let uniform = |v: DVec3, half: f64| {
            let length = v.length();
            let unit = v / length.max(1e-12);

            [unit.x as f32, unit.y as f32, unit.z as f32, (half * length) as f32]
        };
        let [r, g, b] = self.section.unwrap_or_default();
        let (half, kind, vertices) = match &self.shape {
            Shape::Box(half) => (*half, BOX, &[][..]),
            Shape::Cylinder { radius } => (DVec2::splat(*radius), CYLINDER, &[][..]),
            Shape::Polygon(vertices) => (DVec2::ZERO, PRISM, &vertices[..]),
        };
        let mut clip = NO_CLIP;

        clip[0] = [
            at.x as f32,
            at.y as f32,
            at.z as f32,
            if self.inside { CUT_INSIDE } else { CUT_OUTSIDE },
        ];
        clip[1] = uniform(axes[0], half.x);
        clip[2] = uniform(axes[1], half.y);
        clip[3] = uniform(axes[2], self.height / 2.0);
        clip[4] = [r, g, b, if self.section.is_some() { 1.0 } else { 0.0 }];
        clip[5] = [kind, vertices.len() as f32, 0.0, 0.0];
        // The polygon's vertices in local units, two a slot
        for (k, v) in vertices.iter().enumerate() {
            let slot = &mut clip[6 + k / 2];
            let offset = 2 * (k % 2);

            slot[offset] = (v.x * scale) as f32;
            slot[offset + 1] = (v.y * scale) as f32;
        }

        clip
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A test's colors: plaster for the default, grey for any other hexadecimal color, none for another text
    fn rgb(css: &str) -> Option<[f32; 3]> {
        css.starts_with('#')
            .then(|| if css == SECTION { [0.85, 0.81, 0.76] } else { [0.5; 3] })
    }

    #[test]
    fn a_box_takes_its_sizes_as_lengths_and_its_defaults() {
        let volume = ClipVolume::from_json(
            r#"{"shape":"box","position":[2,48],"altitude":5,"width":30,"length":-20,"height":-12,"heading":90}"#,
        )
        .expect("a box");
        let placed = volume.placed(6_378_137.0, rgb);

        assert_eq!(placed.foot, DVec3::new(2.0, 48.0, 5.0));
        assert_eq!(placed.shape, Shape::Box(DVec2::new(15.0, 10.0)));
        // Above the relief, what is inside cut, the faces in the default color
        assert_eq!(
            (placed.height, placed.inside, placed.reference),
            (12.0, true, AltitudeReference::Ground)
        );
        assert!((placed.heading - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        assert_eq!(placed.section, Some([0.85, 0.81, 0.76]));
    }

    #[test]
    fn a_cylinder_above_the_sea_cuts_outside_and_leaves_its_faces_open() {
        let volume = ClipVolume::from_json(
            r#"{"shape":"cylinder","position":[2,48],"radius":4,"height":3,"cut":"outside",
                "altitudeReference":"sea","sectionColor":null}"#,
        )
        .expect("a cylinder");
        let placed = volume.placed(6_378_137.0, rgb);

        assert_eq!(placed.shape, Shape::Cylinder { radius: 4.0 });
        assert_eq!(
            (placed.inside, placed.reference, placed.section),
            (false, AltitudeReference::Sea, None)
        );
    }

    #[test]
    fn a_polygon_has_its_vertices_in_metres_round_their_mean() {
        // A square of two thousandths of a degree a side at the equator
        let volume = ClipVolume::from_json(
            r##"{"shape":"polygon","polygon":[[0,0],[0.002,0],[0.002,0.002],[0,0.002]],"height":3,
                "sectionColor":"#888"}"##,
        )
        .expect("a prism");
        let placed = volume.placed(6_378_137.0, rgb);
        let Shape::Polygon(vertices) = &placed.shape else {
            panic!("a polygon");
        };
        // A thousandth of a degree of a great circle: 111.3 m
        let side = 6_378_137.0_f64.to_radians() * 0.001;

        assert_eq!(placed.foot, DVec3::new(0.001, 0.001, 0.0));
        assert!((vertices[0] - DVec2::new(-side, -side)).length() < 1e-3);
        assert!((vertices[2] - DVec2::new(side, side)).length() < 1e-3);
        assert_eq!((placed.heading, placed.section), (0.0, Some([0.5; 3])));
    }

    #[test]
    fn a_polygon_of_fewer_than_3_or_more_than_16_vertices_is_refused() {
        let polygon = |vertices: usize| {
            let vertices: Vec<[f64; 2]> = (0..vertices).map(|k| [k as f64 * 1e-4, 0.0]).collect();

            ClipVolume::from_json(&format!(r#"{{"shape":"polygon","polygon":{vertices:?},"height":3}}"#))
        };

        assert!(polygon(2).is_err() && polygon(17).is_err());
        assert!(polygon(3).is_ok() && polygon(16).is_ok());
    }

    #[test]
    fn a_polygon_across_the_antimeridian_stays_there() {
        let volume = ClipVolume::from_json(
            r#"{"shape":"polygon","polygon":[[179.999,0],[-179.999,0],[-179.999,0.002],[179.999,0.002]],"height":3}"#,
        )
        .expect("a prism");
        let placed = volume.placed(6_378_137.0, rgb);
        let side = 6_378_137.0_f64.to_radians() * 0.001;

        assert!((placed.foot - DVec3::new(180.0, 0.001, 0.0)).length() < 1e-9);
        assert!(matches!(&placed.shape, Shape::Polygon(v) if (v[1] - DVec2::new(side, -side)).length() < 1e-3));
    }

    #[test]
    fn an_object_without_a_known_shape_is_refused() {
        assert!(ClipVolume::from_json(r#"{"shape":"cone","height":3}"#).is_err());
        assert!(ClipVolume::from_json(r#"{"shape":"box","position":[2,48],"height":3}"#).is_err());
    }

    #[test]
    fn sizes_below_0_are_lengths_for_the_cut_and_its_handles_alike() {
        let volume = |width: f64, length: f64, height: f64| {
            ClipVolume::from_json(&format!(
                r#"{{"shape":"box","position":[2,48],"width":{width},"length":{length},"height":{height}}}"#
            ))
            .expect("a box")
        };

        assert_eq!(volume(-30.0, -20.0, -12.0), volume(30.0, 20.0, 12.0));
    }
}
