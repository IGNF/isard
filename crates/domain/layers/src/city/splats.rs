//! Gaussian splats of one file placed by hand (`map.addSplats`): a scene captured in its own axes (a SOG file,
//! `PlayCanvas`'s compressed splats) set on the globe at a position, turned and scaled. It is drawn as a 3D Tiles layer
//! of one tile: the file is the tile's content and the placement its transform, so the splats load, decode and draw
//! as those of a tileset do. The tileset of that tile is made here (`tileset`) and read from memory by the layer's
//! source (`tiles3d::source::Tiles3dSource::in_memory`). What `map.addSplats` takes is declared for wasm-facade
//! (`api`).

#[cfg(isard_api)]
pub mod api;

use glam::{DMat4, DVec3, DVec4};
use isard_geodesy::body;
use serde::Deserialize;
use serde_json::json;

/// The scene's up axis
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
pub enum Up {
    /// y up, as glTF and `PlayCanvas` (the default)
    #[default]
    #[serde(rename = "y")]
    Y,
    /// y down, as the 3DGS trainers and COLMAP
    #[serde(rename = "-y")]
    MinusY,
    /// z up
    #[serde(rename = "z")]
    Z,
}

/// Where and how a scene is placed: `SplatsOptions` without its URL and its drawing, as the SDK sends it (JSON)
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default)]
pub struct Placement {
    /// Where the scene's origin stands: longitude, latitude (degrees), height over the ellipsoid (metres, 0 if left out)
    pub position: Vec<f64>,
    /// Degrees the scene's x axis is turned by, clockwise as a compass turns (0: x east, 90: x south)
    pub heading: f64,
    /// Metres a unit of the scene
    pub scale: f64,
    /// The scene's up axis
    pub up: Up,
    /// The radius of the scene in its units, for the camera to know when it is in view
    pub radius: f64,
}

impl Default for Placement {
    fn default() -> Self {
        Self {
            position: Vec::new(),
            heading: 0.0,
            scale: 1.0,
            up: Up::Y,
            radius: 100.0,
        }
    }
}

impl Placement {
    /// The placement as the SDK sends it: the JSON of `SplatsOptions`' placing fields, those left out at their defaults
    ///
    /// # Errors
    ///
    /// The text is not such a JSON object, or its position is not a longitude and a latitude, and a height or none
    pub fn from_json(json: &str) -> Result<Self, String> {
        let placement: Self = serde_json::from_str(json).map_err(|e| format!("the splats' placement: {e}"))?;

        if !matches!(placement.position.len(), 2 | 3) {
            return Err("the splats' position is not [longitude, latitude, height]".to_owned());
        }

        Ok(placement)
    }

    /// The matrix from the scene's axes (z up, x turned by `heading` from the east, `scale` metres a unit) to ECEF at
    /// its position: east, north and up there. A y-up scene is turned to z up by the decoder (`gltfUpAxis`); a y-down
    /// one is turned over after it (a half turn about x)
    #[must_use]
    pub fn transform(&self) -> DMat4 {
        let at = |i: usize| self.position.get(i).copied().unwrap_or(0.0);
        let (lon, lat, height) = (at(0), at(1), at(2));
        let [east, north, up] = body::enu(lon, lat);
        let (sin, cos) = self.heading.to_radians().sin_cos();
        // Clockwise from the north: x goes from the east toward the south as the heading grows
        let x = (east * cos - north * sin) * self.scale;
        let y = (north * cos + east * sin) * self.scale;
        let z = up * self.scale;
        let (x, y, z) = if self.up == Up::MinusY { (x, -y, -z) } else { (x, y, z) };
        let origin = body::to_ecef(lon, lat, height);

        DMat4::from_cols(axis(x), axis(y), axis(z), origin.extend(1.0))
    }
}

/// A direction as a matrix column
fn axis(v: DVec3) -> DVec4 {
    v.extend(0.0)
}

/// The tileset of one tile whose content is the file at `url` (absolute: nothing resolves it), placed by `placement`
#[must_use]
pub fn tileset(url: &str, placement: &Placement) -> String {
    let gltf_up = if placement.up == Up::Z { "Z" } else { "Y" };

    json!({
        "asset": { "version": "1.1", "gltfUpAxis": gltf_up },
        "geometricError": 0,
        "root": {
            "boundingVolume": { "sphere": [0, 0, 0, placement.radius] },
            "geometricError": 0,
            "refine": "REPLACE",
            "transform": placement.transform().to_cols_array(),
            "content": { "uri": url },
        },
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_options_left_out_take_their_defaults() {
        let placement = Placement::from_json(r#"{ "position": [2, 48] }"#).expect("placement");

        assert_eq!(placement.heading, 0.0);
        assert_eq!(placement.scale, 1.0);
        assert_eq!(placement.up, Up::Y);
        assert_eq!(placement.radius, 100.0);
    }

    #[test]
    fn splats_without_a_whole_position_are_refused_not_put_at_0_0() {
        for json in ["{}", r#"{ "position": [2.35] }"#] {
            assert!(Placement::from_json(json).is_err(), "{json}");
        }
    }

    #[test]
    fn at_0_0_the_scene_s_x_is_east_and_its_up_is_the_ecef_x_axis() {
        let placement = Placement {
            position: vec![0.0, 0.0, 10.0],
            ..Placement::default()
        };
        let m = placement.transform();

        assert!((m.x_axis.truncate() - DVec3::Y).length() < 1e-12);
        assert!((m.z_axis.truncate() - DVec3::X).length() < 1e-12);
        assert!((m.w_axis.x - 6_378_147.0).abs() < 1e-6);
    }
}
