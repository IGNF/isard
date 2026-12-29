//! What the application asks of the camera (`setCamera`, `easeTo`, `flyTo`, `fitBounds`), read into plain values: a
//! camera with what it leaves out, how the move is animated, a box to frame. Each binding (the page's wasm exports,
//! the native app) only converts its own values into these; the defaults and the choice between a jump, an ease and a
//! flight are made here, once.

use super::flight::{Easing, FlyOptions};
use super::{Movement, Navigation};
use crate::camera::Pose;
use crate::camera::{FitBox, Padding};
use crate::ground::ReliefAltitude;

/// An ease's duration when the application gives none (ms, `easeTo`, `fitBounds`): isard's own (`MapLibre`'s: 500)
pub const EASE_MS: f64 = 600.0;

/// Room left around a framed box when the application gives none (CSS pixels, `fitBounds`)
pub const FIT_PADDING: f64 = 40.0;

/// A camera asked for (`Partial<Camera>`): what it leaves out stays as the camera is
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CameraRequest {
    /// Longitude of the center (degrees)
    pub lon: Option<f64>,
    /// Latitude of the center (degrees)
    pub lat: Option<f64>,
    /// Zoom level
    pub zoom: Option<f64>,
    /// Degrees from straight down
    pub pitch: Option<f64>,
    /// Degrees clockwise from north
    pub bearing: Option<f64>,
}

impl CameraRequest {
    /// The pose asked for, what the request leaves out taken from `current`
    #[must_use]
    pub fn over(self, current: Pose) -> Pose {
        Pose {
            lon: self.lon.unwrap_or(current.lon),
            lat: self.lat.unwrap_or(current.lat),
            zoom: self.zoom.unwrap_or(current.zoom),
            pitch: self.pitch.unwrap_or(current.pitch),
            bearing: self.bearing.unwrap_or(current.bearing),
        }
    }
}

/// How a move is animated, as asked (`AnimationOptions`, `FlyToOptions`): what is left out takes the defaults
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnimationRequest {
    /// Milliseconds
    pub duration: Option<f64>,
    /// Progress over time
    pub easing: Option<Easing>,
    /// How far a flight zooms out on its way (`MapLibre`'s `curve`)
    pub curve: Option<f64>,
    /// A flight's average speed (`MapLibre`'s `speed`: `speed` × `curve` screens per second) when no duration is given
    pub speed: Option<f64>,
}

impl AnimationRequest {
    /// Whether the move is made at once, not from the next frame on (as `MapLibre`'s `_ease`): a call that follows,
    /// given in part (a zoom alone), takes the rest from the camera where the move left it
    fn is_a_jump(&self) -> bool {
        self.duration == Some(0.0)
    }

    /// An ease (`easeTo`): over `EASE_MS` unless a duration (0 jumps), ease-out unless an easing
    #[must_use]
    pub fn ease(self) -> Movement {
        if self.is_a_jump() {
            return Movement::Jump;
        }

        Movement::Ease {
            duration: self.duration.unwrap_or(EASE_MS),
            easing: self.easing.unwrap_or(Easing::EaseOut),
        }
    }

    /// A flight (`flyTo`) over a view whose larger side is `viewport` CSS pixels: `MapLibre`'s curve, speed and
    /// easing unless given; a duration of 0 jumps
    #[must_use]
    pub fn fly(self, viewport: f64) -> Movement {
        if self.is_a_jump() {
            return Movement::Jump;
        }

        let default = FlyOptions::default();

        Movement::Fly {
            viewport,
            options: FlyOptions {
                curve: self.curve.unwrap_or(default.curve),
                speed: self.speed.unwrap_or(default.speed),
                duration: self.duration,
                easing: self.easing.unwrap_or(default.easing),
            },
        }
    }
}

/// Room asked for around a framed box (`FitBoundsOptions.padding`), CSS pixels
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PaddingRequest {
    /// The same on every side
    All(f64),
    /// Top, right, bottom, left: a side left out has none
    Sides([Option<f64>; 4]),
}

/// A box to frame and how (`fitBounds`): what is left out takes the defaults
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FitRequest {
    /// West, south, east, north (degrees); None for what is no box (not four numbers)
    pub bounds: Option<[f64; 4]>,
    /// Metres above the ellipsoid (default 0)
    pub bottom: Option<f64>,
    /// Metres above the ellipsoid (default the bottom)
    pub top: Option<f64>,
    /// Room around the box (default `FIT_PADDING` on every side)
    pub padding: Option<PaddingRequest>,
    /// The camera's pitch there (default the current one)
    pub pitch: Option<f64>,
    /// The camera's bearing there (default the current one)
    pub bearing: Option<f64>,
    /// The closest zoom (default none)
    pub max_zoom: Option<f64>,
    /// A flight zooming out on its way rather than an ease
    pub fly: bool,
    /// Its duration (0 jumps), easing, a flight's curve and speed
    pub animation: AnimationRequest,
}

impl Navigation {
    /// How the camera goes to a pose for `flyTo`: over the larger side of the view
    #[must_use]
    pub fn flight_movement(&self, animation: AnimationRequest) -> Movement {
        animation.fly(self.camera.width.max(self.camera.height))
    }

    /// The pose framing the box asked for and how the camera goes there: a jump for a duration of 0, a flight with
    /// `fly`, else an ease. None for a box that is not one (missing, west past east, south past north)
    #[must_use]
    pub fn fit(&self, ground: &dyn ReliefAltitude, request: FitRequest) -> Option<(Pose, Movement)> {
        let [west, south, east, north] = request.bounds?;
        let bottom = request.bottom.unwrap_or(0.0);
        let padding: Padding = match request.padding {
            None => [FIT_PADDING; 4],
            Some(PaddingRequest::All(all)) => [all; 4],
            Some(PaddingRequest::Sides(sides)) => sides.map(|side| side.unwrap_or(0.0)),
        };
        let current = self.pose();
        let fit = FitBox {
            west,
            south,
            east,
            north,
            bottom,
            top: request.top.unwrap_or(bottom),
        };
        let angles = (
            request.pitch.unwrap_or(current.pitch),
            request.bearing.unwrap_or(current.bearing),
        );
        let pose = self.framing(ground, fit, padding, angles, request.max_zoom.unwrap_or(f64::INFINITY))?;
        let movement = if request.fly {
            self.flight_movement(request.animation)
        } else {
            request.animation.ease()
        };

        Some((pose, movement))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DVec2;

    /// Relief at sea level everywhere
    struct Sea;

    impl ReliefAltitude for Sea {
        fn relief_at(&self, _: DVec2) -> Option<f64> {
            Some(0.0)
        }
    }

    fn navigation() -> Navigation {
        let mut nav = Navigation::default();

        (nav.camera.width, nav.camera.height) = (800.0, 600.0);
        nav.set_camera(Pose {
            lon: 0.0,
            lat: 0.0,
            zoom: 3.0,
            pitch: 40.0,
            bearing: 10.0,
        });
        nav
    }

    #[test]
    fn a_partial_camera_keeps_what_it_leaves_out() {
        let current = Pose {
            lon: 1.0,
            lat: 2.0,
            zoom: 3.0,
            pitch: 10.0,
            bearing: 20.0,
        };
        let asked = CameraRequest {
            zoom: Some(6.0),
            ..CameraRequest::default()
        };

        assert_eq!(asked.over(current), Pose { zoom: 6.0, ..current });
    }

    #[test]
    fn an_ease_lasts_600_ms_eased_out_unless_asked() {
        assert_eq!(
            AnimationRequest::default().ease(),
            Movement::Ease {
                duration: 600.0,
                easing: Easing::EaseOut
            }
        );

        let asked = AnimationRequest {
            duration: Some(100.0),
            easing: Some(Easing::Bezier),
            ..AnimationRequest::default()
        };

        assert_eq!(
            asked.ease(),
            Movement::Ease {
                duration: 100.0,
                easing: Easing::Bezier
            }
        );
    }

    #[test]
    fn a_flight_takes_maplibres_defaults_over_the_larger_side() {
        let nav = navigation();
        let asked = AnimationRequest {
            speed: Some(2.0),
            ..AnimationRequest::default()
        };

        assert_eq!(
            nav.flight_movement(asked),
            Movement::Fly {
                viewport: 800.0,
                options: FlyOptions {
                    speed: 2.0,
                    ..FlyOptions::default()
                }
            }
        );
    }

    #[test]
    fn a_move_of_no_duration_jumps() {
        let at_once = AnimationRequest {
            duration: Some(0.0),
            ..AnimationRequest::default()
        };

        assert_eq!(at_once.clone().ease(), Movement::Jump);
        assert_eq!(at_once.fly(1000.0), Movement::Jump);
    }

    #[test]
    fn fit_jumps_for_no_duration_flies_with_fly_else_eases() {
        let nav = navigation();
        let request = |duration: Option<f64>, fly: bool| FitRequest {
            bounds: Some([2.0, 48.0, 3.0, 49.0]),
            fly,
            animation: AnimationRequest {
                duration,
                ..AnimationRequest::default()
            },
            ..FitRequest::default()
        };
        let movement = |r| nav.fit(&Sea, r).map(|(_, movement)| movement);

        assert_eq!(movement(request(Some(0.0), true)), Some(Movement::Jump));
        assert!(matches!(movement(request(None, true)), Some(Movement::Fly { .. })));
        assert_eq!(movement(request(None, false)), Some(AnimationRequest::default().ease()));
    }

    #[test]
    fn fit_keeps_the_current_pitch_and_bearing_unless_asked_and_stops_at_max_zoom() {
        let nav = navigation();
        let fit = |pitch: Option<f64>, max_zoom: Option<f64>| {
            nav.fit(
                &Sea,
                FitRequest {
                    bounds: Some([2.0, 48.0, 2.001, 48.001]),
                    pitch,
                    max_zoom,
                    ..FitRequest::default()
                },
            )
            .map(|(pose, _)| pose)
        };
        let kept = fit(None, None).expect("a box");
        let asked = fit(Some(0.0), Some(12.0)).expect("a box");

        assert_eq!((kept.pitch, kept.bearing), (40.0, 10.0));
        assert!(kept.zoom > 12.0, "a small box framed close: {}", kept.zoom);
        assert_eq!((asked.pitch, asked.bearing, asked.zoom), (0.0, 10.0, 12.0));
        assert!((asked.lon - 2.0005).abs() < 1e-6 && (asked.lat - 48.0005).abs() < 1e-6);
    }

    #[test]
    fn fit_leaves_more_room_with_more_padding() {
        let nav = navigation();
        let zoom = |padding| {
            nav.fit(
                &Sea,
                FitRequest {
                    bounds: Some([4.0, 44.0, 5.0, 45.0]),
                    padding,
                    ..FitRequest::default()
                },
            )
            .map(|(pose, _)| pose.zoom)
            .expect("a box")
        };
        let default = zoom(None);

        assert_eq!(default, zoom(Some(PaddingRequest::All(FIT_PADDING))));
        assert!(zoom(Some(PaddingRequest::All(200.0))) < default);
        assert!(zoom(Some(PaddingRequest::Sides([Some(0.0), None, None, None]))) > default);
    }

    #[test]
    fn fit_refuses_what_is_no_box() {
        let nav = navigation();
        let fit = |bounds| {
            nav.fit(
                &Sea,
                FitRequest {
                    bounds,
                    ..FitRequest::default()
                },
            )
        };

        assert_eq!(fit(None), None);
        assert_eq!(fit(Some([5.0, 44.0, 4.0, 45.0])), None);
        assert_eq!(fit(Some([4.0, 45.0, 5.0, 44.0])), None);
    }
}
