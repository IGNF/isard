//! Projectors: a camera's image (a video, a photo) thrown onto the scene from where the camera stood, as it saw it.
//! What the page sets (the camera's place, its heading, tilt and roll, its angles of view, its range), and the view
//! from it in the local frame of the camera's view: the engines draw the solid scene's depth from there and lay the
//! image over the pixels that view sees

use glam::{DQuat, DVec2, DVec3};
use isard_graphic_engine::renderer::projections::projectors::ProjectorFrame;
use isard_map::camera::View;
use isard_map::camera::observer::{Cone, Eye, Observer};
use isard_rhi::memory::Object;
use serde::{Deserialize, Serialize};

/// What a camera's height is above
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum AltitudeReference {
    /// The relief under it
    #[default]
    Ground,
    /// The sea level (an aircraft's altitude)
    Sea,
}

/// A camera an image is thrown from, as it saw the scene: what it leaves out takes the projector's defaults. The page
/// gives it as JSON (`addProjectedImage`, `addVideo`), `klvCamera` makes it from a drone video's metadata
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(isard_api, api(record, module = "imagery", json))]
pub struct ProjectorCamera {
    /// Where it stands
    #[cfg_attr(isard_api, api(ts = "LonLat"))]
    pub position: [f64; 2],
    /// Metres above the ground (default 10), or above sea level
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    /// What `height` is above: `'ground'`, the relief under it (the default), or `'sea'` (an aircraft's altitude)
    #[cfg_attr(isard_api, api(ts = "'ground' | 'sea'"))]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub altitude_reference: Option<AltitudeReference>,
    /// Metres it throws the image to (default 500)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub range: Option<f64>,
    /// Degrees clockwise from north it looks (default 0)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<f64>,
    /// Degrees above the horizon it looks, negative below (default 0)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tilt: Option<f64>,
    /// Degrees about its axis, its right side down (default 0)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roll: Option<f64>,
    /// Angle of view across, degrees (default 60)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fov: Option<f64>,
    /// Angle of view up and down, degrees (default: from `fov` and the image's width and height)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertical_fov: Option<f64>,
}

impl ProjectorCamera {
    /// A camera thrown from nowhere, nothing drawn (a drone video's before its metadata is read)
    pub const NOWHERE: Self = Self {
        position: [0.0, 0.0],
        height: None,
        altitude_reference: None,
        range: Some(1.0),
        direction: None,
        tilt: None,
        roll: None,
        fov: Some(1.0),
        vertical_fov: None,
    };
}

/// A camera an image is thrown from
#[derive(Clone, Copy, Debug)]
pub struct Projector {
    /// Where it stands (metres above the ground) and how far it throws
    pub observer: Observer,
    /// Where it looks, and its angles of view
    pub cone: Cone,
    /// Degrees about its axis, its right side down
    pub roll: f64,
    /// Whether its height is above sea level (an aircraft's altitude), not above the ground under it
    pub above_sea: bool,
}

impl Projector {
    /// The projector of `camera`, its defaults filled and its values held within reach; its angle of view up, where
    /// not given, from the one across and the image's `size` (width, height in pixels; 16:9 before it is known)
    #[must_use]
    pub fn from_camera(camera: &ProjectorCamera, size: Option<(u32, u32)>) -> Self {
        let or = |value: Option<f64>, default: f64| value.filter(|v| v.is_finite()).unwrap_or(default);
        let aspect = size
            .filter(|&(width, height)| width > 0 && height > 0)
            .map_or(9.0 / 16.0, |(width, height)| f64::from(height) / f64::from(width));
        let across = camera.fov.unwrap_or(60.0);
        let up = camera
            .vertical_fov
            .unwrap_or_else(|| 2.0 * ((across / 2.0).to_radians().tan() * aspect).atan().to_degrees());

        Self {
            observer: Observer {
                position: DVec2::new(
                    or(Some(camera.position[0]), 0.0),
                    or(Some(camera.position[1]), 0.0).clamp(-85.0, 85.0),
                ),
                height: or(camera.height, 10.0).clamp(0.0, 100_000.0),
                range: or(camera.range, 500.0).clamp(1.0, 100_000.0),
                cone: None,
            },
            cone: Cone {
                heading: or(camera.direction, 0.0),
                tilt: or(camera.tilt, 0.0).clamp(-90.0, 90.0),
                across: or(Some(across), 60.0).clamp(1.0, 170.0),
                up: or(Some(up), 40.0).clamp(1.0, 170.0),
            },
            roll: or(camera.roll, 0.0),
            above_sea: camera.altitude_reference == Some(AltitudeReference::Sea),
        }
    }

    /// Its axes in the local frame (x east, y south, z up), rolled: right, up, forward. Looking straight down, the
    /// heading still turns it (its up towards the heading)
    #[must_use]
    pub fn axes(&self) -> [DVec3; 3] {
        let [right, up, forward] = self.cone.axes();
        let roll = DQuat::from_axis_angle(forward, -self.roll.to_radians());

        [roll * right, roll * up, forward]
    }

    /// The view from it in the local frame of `view` (`eye` its eye there): the scene within its angles of view, from
    /// its near plane to its range. As the viewshed's faces, mirrored across (the local frame's y is south): its right
    /// at clip x = -1, the image's u is `0.5 - x / 2`
    #[must_use]
    pub fn view(&self, view: &View, eye: &Eye) -> View {
        let [_, up, forward] = self.axes();
        let (x, y) = self.cone.tangents();

        view.looking((eye.eye, forward, up), (2.0 * y.atan(), x / y), (eye.near, eye.far))
    }

    /// Its eye in the local frame of `view`, `ground` the relief's altitude under it (metres, 0 without; left out for a
    /// height above sea level)
    #[must_use]
    pub fn eye(&self, view: &View, ground: f64) -> Eye {
        self.observer.eye(view, if self.above_sea { 0.0 } else { ground })
    }

    /// The view from it in the local frame of `view` (its depth of the solid scene is drawn from there), and what its
    /// pass reads of a frame on a canvas of `canvas` (device pixels): `ground` the relief's altitude under it, `flat`
    /// whether the scene is (no relief, no globe), its image at `opacity`, `camera_depth` the camera's depth of the
    /// solid scene
    #[must_use]
    pub fn frame(
        &self,
        view: &View,
        (ground, flat): (f64, bool),
        (canvas, opacity): ((u32, u32), f32),
        camera_depth: Object,
    ) -> (View, ProjectorFrame) {
        let eye = self.eye(view, ground);
        let from = self.view(view, &eye);
        let frame = ProjectorFrame {
            inverse: view.inverse,
            view_proj: from.view_proj,
            eye: eye.eye,
            flat,
            reach: (eye.range, eye.near, eye.far, eye.per_metre),
            canvas,
            opacity,
            camera_depth,
        };

        (from, frame)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A camera at `position` and `height`, looking `direction`, `tilt`, its angles of view `fov`, `up`
    fn camera(
        position: [f64; 2],
        (height, range): (f64, f64),
        (direction, tilt): (f64, f64),
        (fov, up): (f64, f64),
    ) -> ProjectorCamera {
        ProjectorCamera {
            position,
            height: Some(height),
            range: Some(range),
            direction: Some(direction),
            tilt: Some(tilt),
            fov: Some(fov),
            vertical_fov: Some(up),
            ..ProjectorCamera::default()
        }
    }

    #[test]
    fn a_camera_and_its_defaults() {
        let given = ProjectorCamera {
            position: [2.0, 48.0],
            height: Some(f64::NAN),
            range: Some(300.0),
            direction: Some(90.0),
            tilt: Some(-30.0),
            ..ProjectorCamera::default()
        };
        let p = Projector::from_camera(&given, None);

        assert!((p.observer.height - 10.0).abs() < 1e-12);
        assert!((p.observer.range - 300.0).abs() < 1e-12);
        // Its angle up from the one across on a 16:9 image
        assert!((p.cone.across - 60.0).abs() < 1e-12 && (p.cone.up - 35.983_397_771_357_62).abs() < 1e-9);
        assert!(p.roll.abs() < 1e-12);
        assert!(!p.above_sea);
    }

    #[test]
    fn a_height_above_sea_level_leaves_the_ground_out() {
        let view = isard_map::camera::Camera::new(0.0, 0.0, 12.0).view();
        let above_ground = camera([0.0, 0.0], (1000.0, 5000.0), (0.0, -30.0), (20.0, 10.0));
        let above_sea = ProjectorCamera {
            altitude_reference: Some(AltitudeReference::Sea),
            ..above_ground
        };
        let ground = Projector::from_camera(&above_ground, None).eye(&view, 400.0).eye;
        let sea = Projector::from_camera(&above_sea, None).eye(&view, 400.0).eye;

        // Above the ground, 400 m higher than above sea level
        assert!(ground.z > sea.z);
        assert!(Projector::from_camera(&above_sea, None).above_sea);
    }

    #[test]
    fn a_roll_turns_the_image_about_the_axis() {
        let mut p = Projector::from_camera(&camera([0.0, 0.0], (10.0, 100.0), (90.0, 0.0), (60.0, 40.0)), None);
        let [right, up, forward] = p.axes();

        // Looking east: the right south, the up up
        assert!((forward - DVec3::X).length() < 1e-9);
        assert!((right - DVec3::Y).length() < 1e-9 && (up - DVec3::Z).length() < 1e-9);
        // Its right side down by 90°: the right now down, the up south
        p.roll = 90.0;

        let [right, up, _] = p.axes();

        assert!((right - DVec3::NEG_Z).length() < 1e-9, "{right}");
        assert!((up - DVec3::Y).length() < 1e-9, "{up}");
    }

    #[test]
    fn its_view_sees_along_its_axis_within_its_angles() {
        let view = isard_map::camera::Camera::new(0.0, 0.0, 17.0).view();
        let p = Projector::from_camera(&camera([0.0, 0.0], (10.0, 100.0), (90.0, 0.0), (90.0, 60.0)), None);
        let eye = Eye {
            eye: DVec3::ZERO,
            per_metre: 1.0,
            range: 100.0,
            near: 0.5,
            far: 105.0,
        };
        let m = p.view(&view, &eye).view_proj;
        let at = |q: DVec3| {
            let c = m * q.extend(1.0);

            c.truncate() / c.w
        };

        // Straight ahead: the middle of the image, between its planes
        let ahead = at(DVec3::new(50.0, 0.0, 0.0));

        assert!(ahead.x.abs() < 1e-9 && ahead.y.abs() < 1e-9 && ahead.z > -1.0 && ahead.z < 1.0);
        // 45° to its right (south): the image's right edge (mirrored: x = -1); 30° up: its top edge
        assert!((at(DVec3::new(50.0, 50.0, 0.0)).x + 1.0).abs() < 1e-9);
        assert!((at(DVec3::new(50.0, 0.0, 50.0 * 30f64.to_radians().tan())).y - 1.0).abs() < 1e-9);
    }
}
