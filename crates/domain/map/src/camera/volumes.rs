//! How a view sees the bounding volumes of a tree that is not one of Web Mercator tiles (a 3D Tiles tileset, a point
//! cloud's octrees): each node's sphere, and its oriented box where it has one, kept inside the frustum and in front of
//! the globe's horizon; its distance to the eye, its geometric error on screen, the order it loads in. A box on the
//! ground (`Focus`) has its nodes refined to the finest whatever their error, first, in view or not.
//!
//! `StreamedVolumes` is what the streaming of such a tree traverses with (`isard_graphic_engine::streaming::View`),
//! each node's volume read by its key from the source that knows it, in f64 (`map::camera::tiles` is its twin for the
//! Web Mercator tiles). Its nodes load the largest error first; `foveal` puts those near the middle of the screen
//! before the others, as Potree-Next weights a point cloud's nodes.

use super::View;
use glam::{DVec3, DVec4};
use isard_geodesy::body::Body;
use isard_geodesy::crs::longitude_near;
use isard_graphic_engine::spatial::SpatialTree;
use isard_graphic_engine::streaming::{self, Frustum, Measure};
use std::borrow::Borrow;

/// A node's bounding volume, as its source read it
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Volume {
    /// Longitude, latitude (degrees) and height (metres) of its bounding sphere's center
    pub center: DVec3,
    /// Its bounding sphere's radius (metres); infinite for a node everywhere (a tileset not read yet)
    pub radius: f64,
    /// Its geometric error (metres): how far its content may be from the full detail
    pub error: f64,
    /// An oriented box, far tighter than the sphere for a flat tile (a city's, a kilometre wide and tens of metres
    /// high); none when the source gives only a sphere, or a box too large to be measured as one
    pub oriented: Option<OrientedBox>,
    /// On the ground, whose height the source does not know (the footprint of a file not read yet, its center at height
    /// 0): measured on the ground of the view's center, in view when the ground there is anywhere from height 0 to
    /// twice that of the center (a valley at the center with summits round it, as the tiles without a relief's top)
    pub on_ground: bool,
}

impl Volume {
    /// The volume of a node that holds everything (the root tileset, before it is read): always in view, always
    /// refined
    pub const EVERYWHERE: Self = Self {
        center: DVec3::ZERO,
        radius: f64::INFINITY,
        error: f64::INFINITY,
        oriented: None,
        on_ground: false,
    };

    /// The volume with the ground it stands on at `height`, give or take `margin` (metres)
    fn standing_at(&self, height: f64, margin: f64) -> Self {
        let up = DVec3::Z * height;

        Self {
            center: self.center + up,
            radius: self.radius.hypot(margin),
            oriented: self.oriented.map(|b| OrientedBox {
                center: b.center + up,
                axes: [b.axes[0], b.axes[1], b.axes[2] + DVec3::Z * margin],
            }),
            ..*self
        }
    }

    /// The box about its bounding sphere: west, south, east, north (degrees, the latitudes within the poles), bottom
    /// and top (metres) on `body`; a tileset of any URL framed by `fitBounds`
    #[must_use]
    pub fn degrees_box(&self, body: &Body) -> [f64; 6] {
        let [lon, lat, height] = self.center.to_array();
        let dlat = self.radius / body.metres_per_degree();
        let dlon = dlat / lat.to_radians().cos().max(0.01);

        [
            lon - dlon,
            (lat - dlat).max(-90.0),
            lon + dlon,
            (lat + dlat).min(90.0),
            height - self.radius,
            height + self.radius,
        ]
    }
}

/// An oriented box bounding a node, in the east-north-up frame at its center
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OrientedBox {
    /// Longitude, latitude (degrees) and height (metres) of its center
    pub center: DVec3,
    /// Its half-axes, in metres east, north and up at its center
    pub axes: [DVec3; 3],
}

/// A box on the ground whose nodes are refined to the finest, first, whatever their error and in view or not: a
/// feature framed to be found in them (its finest geometry, its ID). Longitudes and latitudes in degrees, heights in
/// metres
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Focus {
    /// Its western longitude
    pub west: f64,
    /// Its southern latitude
    pub south: f64,
    /// Its eastern longitude, past 180° for a box across the antimeridian
    pub east: f64,
    /// Its northern latitude
    pub north: f64,
    /// Its lowest height
    pub bottom: f64,
    /// Its highest height
    pub top: f64,
}

impl Focus {
    /// Whether a volume's bounding sphere meets the box on `body` (the sphere's radius taken in degrees at its
    /// latitude), whichever side of the antimeridian each is written on
    #[must_use]
    pub fn meets(&self, volume: &Volume, body: &Body) -> bool {
        let [lon, lat, height] = volume.center.to_array();
        // The way round the body that is nearest the box: one across the antimeridian is met from either side
        let lon = longitude_near(lon, f64::midpoint(self.west, self.east));
        let dlat = volume.radius / body.metres_per_degree();
        let dlon = dlat / lat.to_radians().cos().max(1e-6);

        lon + dlon >= self.west
            && lon - dlon <= self.east
            && lat + dlat >= self.south
            && lat - dlat <= self.north
            && height + volume.radius >= self.bottom
            && height - volume.radius <= self.top
    }
}

/// A volume as a view sees it
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    /// Its geometric error on screen (CSS pixels)
    pub error: f64,
    /// Its distance to the eye (pixels of the view's local frame): to the nearer of its sphere and its box
    pub distance: f64,
    /// Its sphere's center in the view's local frame (pixels)
    pub center: DVec3,
}

impl View {
    /// How `volume` appears in this view, whose frustum is `frustum` (`View::frustum`): None when it is out of the
    /// frustum or behind the globe's horizon (by its sphere, then by its box)
    #[must_use]
    pub fn measure_volume(&self, frustum: &Frustum, volume: &Volume) -> Option<Seen> {
        // The height of the ground at the view's center, which a volume on the ground stands at
        let ground = if volume.on_ground {
            self.lift / self.pixels_per_metre(volume.center.y)
        } else {
            0.0
        };

        if ground == 0.0 {
            return Placed::of(self, volume).seen(self, frustum, volume.error);
        }

        let standing = Placed::of(self, &volume.standing_at(ground, 0.0));

        standing.seen(self, frustum, volume.error).or_else(|| {
            // Out of view at that height: in view if the ground may be higher or lower there, measured as before
            Placed::of(self, &volume.standing_at(ground, ground.abs()))
                .in_view(self, frustum)
                .then(|| standing.measured(self, volume.error))
        })
    }

    /// Whether the eye is inside `volume`: in its box where it has one, else in its sphere (a box whose
    /// half-axis is past 10 km has none)
    #[must_use]
    pub fn eye_is_in(&self, volume: &Volume) -> bool {
        let radius = volume.radius * self.pixels_per_metre(volume.center.y);

        self.geodetic(volume.center).distance(self.eye) <= radius
            && volume
                .oriented
                .as_ref()
                .is_none_or(|b| ViewBox::of(self, b).distance(self.eye) <= 1e-6)
    }

    /// The angle (radians) between the line of sight (the eye to the view's center) and the eye to `center`, a point of
    /// the view's local frame (`Seen::center`): 0 in the middle of the screen
    #[must_use]
    pub fn off_axis(&self, center: DVec3) -> f64 {
        let sight = (DVec3::new(0.0, 0.0, self.lift) - self.eye).normalize_or_zero();

        sight
            .dot((center - self.eye).normalize_or_zero())
            .clamp(-1.0, 1.0)
            .acos()
    }
}

/// A volume placed in a view's local frame (pixels)
struct Placed {
    /// Its sphere's center
    center: DVec3,
    /// Its sphere's radius
    radius: f64,
    /// Its box, where it has one: out of view though its sphere is not, and farther (the larger of the two distances,
    /// each a bound of the node's)
    oriented: Option<ViewBox>,
    /// Pixels a metre at its latitude
    scale: f64,
}

impl Placed {
    fn of(view: &View, volume: &Volume) -> Self {
        let scale = view.pixels_per_metre(volume.center.y);

        Self {
            center: view.geodetic(volume.center),
            radius: volume.radius * scale,
            oriented: volume.oriented.as_ref().map(|b| ViewBox::of(view, b)),
            scale,
        }
    }

    /// Whether it is in the frustum and in front of the globe's horizon
    fn in_view(&self, view: &View, frustum: &Frustum) -> bool {
        frustum.reaches_sphere(self.center, self.radius)
            && !view.behind_horizon(self.center, self.radius)
            && self.oriented.as_ref().is_none_or(|b| !b.outside(&frustum.planes))
    }

    /// Its distance and its error on screen (`error`, metres), in view or not
    fn measured(&self, view: &View, error: f64) -> Seen {
        let sphere = self.center.distance(view.eye) - self.radius;
        let distance = self
            .oriented
            .as_ref()
            .map_or(sphere, |b| sphere.max(b.distance(view.eye)))
            .max(1e-6);

        Seen {
            error: error * self.scale * view.scale_at(distance),
            distance,
            center: self.center,
        }
    }

    /// `measured`, None out of view
    fn seen(&self, view: &View, frustum: &Frustum, error: f64) -> Option<Seen> {
        self.in_view(view, frustum).then(|| self.measured(view, error))
    }
}

/// A box in a view's local frame (pixels): its center and half-axes through the view's linear map at its center
/// (`View::enu_matrix`)
struct ViewBox {
    center: DVec3,
    axes: [DVec3; 3],
}

impl ViewBox {
    fn of(view: &View, oriented: &OrientedBox) -> Self {
        let map = view.enu_matrix(oriented.center);

        Self {
            center: map.w_axis.truncate(),
            axes: oriented.axes.map(|a| map.transform_vector3(a)),
        }
    }

    /// Wholly behind one of the frustum's planes: its center farther behind it than the box reaches across it
    fn outside(&self, planes: &[DVec4; 6]) -> bool {
        planes.iter().any(|p| {
            let normal = p.truncate();

            normal.dot(self.center) + p.w < -self.axes.iter().map(|a| normal.dot(*a).abs()).sum::<f64>()
        })
    }

    /// Distance from `eye` to the box: to its point nearest along each axis (the axes square to one another, as the
    /// projections are conformal)
    fn distance(&self, eye: DVec3) -> f64 {
        let d = eye - self.center;
        let nearest = self.axes.iter().fold(self.center, |p, &a| {
            let reach = a.length_squared();

            if reach > 0.0 {
                p + a * (d.dot(a) / reach).clamp(-1.0, 1.0)
            } else {
                p
            }
        });

        eye.distance(nearest)
    }
}

/// The nodes in a focus box come before every other: their priority this far under any error on screen, the nearest
/// first among them
const FOCUS_FIRST: f64 = 1e12;

/// A view as the streaming of a tree of bounding volumes traverses with it: each node measured by its volume, read by
/// its key (`volume`: a volume the source holds, or one it computes); the nodes of a focus box refined to the finest,
/// first, in view or not
pub struct StreamedVolumes<'a, F> {
    view: &'a View,
    /// The view's frustum, computed once a traversal
    frustum: Frustum,
    focus: Option<Focus>,
    /// The nodes near the middle of the screen wanted first (`foveal`)
    foveal: bool,
    /// The volume of a node, by its source's key
    volume: F,
}

impl<'a, F: Fn(u64) -> V, V: Borrow<Volume>> StreamedVolumes<'a, F> {
    /// The measure of `view`, its nodes' volumes read by `volume`, the nodes meeting `focus` refined to the finest
    pub fn new(view: &'a View, focus: Option<Focus>, volume: F) -> Self {
        Self {
            frustum: view.frustum(),
            view,
            focus,
            foveal: false,
            volume,
        }
    }

    /// The nodes near the middle of the screen wanted first: a node's error divided by one plus twice its angle from
    /// the line of sight (radians), a node at the edge of the screen asked after a finer one in the middle. The idea is
    /// Potree-Next's, which weights a node by its distance to the middle of the screen; the formula is isard's own
    #[must_use]
    pub fn foveal(self) -> Self {
        Self { foveal: true, ..self }
    }
}

impl<F: Fn(u64) -> V, V: Borrow<Volume>> streaming::View for StreamedVolumes<'_, F> {
    /// The node's volume as the view sees it: its error on screen, the largest wanted first (the coarse tiles and the
    /// near ones: the most visible gaps, as Cesium orders the requests of tiles that add to
    /// their parent), those near the middle of the screen first
    /// when `foveal`. A node meeting the focus box is refined whatever its error and comes first, the nearest first;
    /// out of view, it is measured all the same
    fn measure<C>(&self, tree: &SpatialTree<C>, node: u32) -> Option<Measure> {
        let volume = (self.volume)(tree.key(node));
        let volume = volume.borrow();
        let seen = self.view.measure_volume(&self.frustum, volume);

        if self.focus.is_some_and(|focus| focus.meets(volume, &self.view.body)) {
            let distance = seen.map_or(FOCUS_FIRST / 2.0, |s| s.distance.min(FOCUS_FIRST / 2.0));

            return Some(Measure {
                error: f64::INFINITY,
                priority: distance - FOCUS_FIRST,
            });
        }

        seen.map(|seen| {
            let priority = if self.foveal {
                -seen.error / (1.0 + 2.0 * self.view.off_axis(seen.center))
            } else {
                -seen.error
            };

            Measure {
                error: seen.error,
                priority,
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::Camera;
    use super::*;

    fn view(zoom: f64, pitch: f64) -> View {
        let mut camera = Camera::new(3.06, 50.63, zoom);

        (camera.width, camera.height) = (1200.0, 800.0);
        camera.set_view(3.06, 50.63, zoom, pitch, 0.0);
        camera.view()
    }

    #[test]
    fn a_spheres_box_spans_its_radius_in_degrees_and_metres() {
        let volume = Volume {
            center: DVec3::new(2.35, 60.0, 100.0),
            ..sphere(0.0, 0.0, 1_113.194_907_9)
        };
        let [west, south, east, north, bottom, top] = volume.degrees_box(&Body::EARTH);

        // A hundredth of a degree of latitude; twice that of longitude at 60°, where a degree is half as long
        assert!((north - south - 0.02).abs() < 1e-9);
        assert!((east - west - 0.04).abs() < 1e-9);
        assert!((bottom + 1_013.194_907_9).abs() < 1e-9 && (top - 1_213.194_907_9).abs() < 1e-9);

        // The Moon's degree is 30.323 km (2π × 1737.4 km / 360): the same sphere spans 3.67 times more of them
        let [_, south, _, north, ..] = volume.degrees_box(&Body::MOON);

        assert!((north - south - 2.0 * 1_113.194_907_9 / 30_323.35).abs() < 1e-7);
    }

    #[test]
    fn a_focus_meets_a_volume_written_across_the_antimeridian() {
        let focus = Focus {
            west: 179.99,
            south: -0.01,
            east: 180.01,
            north: 0.01,
            bottom: 0.0,
            top: 100.0,
        };

        assert!(focus.meets(&sphere(-179.995, 0.0, 10.0), &Body::EARTH));
        assert!(!focus.meets(&sphere(-179.9, 0.0, 10.0), &Body::EARTH));
    }

    #[test]
    fn through_parallel_rays_a_far_volume_has_the_error_of_a_near_one() {
        let mut camera = Camera::new(3.06, 50.63, 15.0);

        (camera.width, camera.height, camera.pitch, camera.orthographic) = (1200.0, 800.0, 60.0, true);

        let view = camera.view();

        // 8 m of error at the center's scale, 700 m north of the center as well as 700 m south
        for lat in [50.623, 50.63, 50.637] {
            let seen = view
                .measure_volume(&view.frustum(), &sphere(3.06, lat, 10.0))
                .expect("in view");

            assert!(
                (seen.error - 8.0 * view.pixels_per_metre(lat)).abs() < 1e-9,
                "{lat}: {seen:?}"
            );
        }
    }

    fn sphere(lon: f64, lat: f64, radius: f64) -> Volume {
        Volume {
            center: DVec3::new(lon, lat, 30.0),
            radius,
            error: 8.0,
            oriented: None,
            on_ground: false,
        }
    }

    #[test]
    fn a_flat_tile_is_measured_by_its_box_not_its_sphere() {
        // A tile 2 km wide and 20 m high under a camera looking down: its sphere reaches far nearer the eye than its
        // box, and it is measured several times too coarse by it
        let view = view(15.0, 0.0);
        let frustum = view.frustum();
        let flat = Volume {
            oriented: Some(OrientedBox {
                center: DVec3::new(3.06, 50.63, 30.0),
                axes: [DVec3::X * 1000.0, DVec3::Y * 1000.0, DVec3::Z * 10.0],
            }),
            ..sphere(3.06, 50.63, 1414.0)
        };
        let by_sphere = view
            .measure_volume(&frustum, &Volume { oriented: None, ..flat })
            .unwrap();
        let by_box = view.measure_volume(&frustum, &flat).unwrap();

        assert!(by_box.distance > 4.0 * by_sphere.distance, "{by_box:?} {by_sphere:?}");
        assert!(by_box.error * 4.0 < by_sphere.error);
    }

    #[test]
    fn a_footprint_is_in_view_over_a_relief_its_height_unknown() {
        // A ground 2 000 m high seen at a pitch of 60°, the eye 1 500 m away: the lowest ray meets height 0 more than a
        // kilometre behind what the camera looks at
        let mut camera = Camera::new(6.86, 45.83, 16.0);

        (camera.width, camera.height) = (1200.0, 800.0);
        camera.pitch = 60.0;
        camera.elevation = 2000.0;

        let view = camera.view();
        let frustum = view.frustum();
        // A square of 200 m the camera looks at, its height not known
        let at = |lat: f64| {
            let center = DVec3::new(6.86, lat, 0.0);

            Volume {
                center,
                radius: 142.0,
                error: 8.0,
                oriented: Some(OrientedBox {
                    center,
                    axes: [DVec3::X * 100.0, DVec3::Y * 100.0, DVec3::ZERO],
                }),
                on_ground: true,
            }
        };
        let seen = view
            .measure_volume(&frustum, &at(45.83))
            .expect("what the camera looks at");

        // Measured on the ground of the view's center, not two kilometres under it
        assert!((seen.distance / view.center_distance - 1.0).abs() < 0.2, "{seen:?}");
        assert!(
            view.measure_volume(
                &frustum,
                &Volume {
                    on_ground: false,
                    ..at(45.83)
                }
            )
            .is_none(),
            "at height 0, below the screen"
        );
        // A summit nearer the eye than the center, at the same place on the map as ground out of view: may be in view
        assert!(view.measure_volume(&frustum, &at(45.822)).is_some());
        // Well behind the eye, whatever its height
        assert!(view.measure_volume(&frustum, &at(45.6)).is_none());
    }

    #[test]
    fn the_eye_is_in_a_volume_it_stands_in() {
        // Looking straight down: the eye over the center, at its height
        let seen = view(15.0, 0.0);
        let height = (seen.eye.z / seen.pixels_per_metre(50.63)).round();
        let at = |height: f64, radius: f64| Volume {
            center: DVec3::new(3.06, 50.63, height),
            ..sphere(3.06, 50.63, radius)
        };
        // A box 400 m wide and 40 m high
        let boxed = |height: f64| Volume {
            oriented: Some(OrientedBox {
                center: DVec3::new(3.06, 50.63, height),
                axes: [DVec3::X * 200.0, DVec3::Y * 200.0, DVec3::Z * 20.0],
            }),
            ..at(height, 300.0)
        };

        assert!(seen.eye_is_in(&at(height - 90.0, 100.0)));
        assert!(!seen.eye_is_in(&at(height - 110.0, 100.0)));
        assert!(seen.eye_is_in(&boxed(height - 15.0)));
        // In the sphere, out of the box
        assert!(!seen.eye_is_in(&boxed(height - 50.0)));
    }

    #[test]
    fn what_is_behind_the_eye_or_the_horizon_is_out_of_view() {
        let near = view(14.0, 60.0);
        let frustum = near.frustum();

        assert!(near.measure_volume(&frustum, &sphere(3.06, 50.63, 100.0)).is_some());
        // Well behind the eye, south of a view looking north
        assert!(near.measure_volume(&frustum, &sphere(3.06, 50.4, 100.0)).is_none());

        // On the globe, the far side of the Earth
        let globe = view(2.0, 0.0);

        assert!(
            globe
                .measure_volume(&globe.frustum(), &sphere(-176.94, -50.63, 1000.0))
                .is_none()
        );
        assert!(
            globe
                .measure_volume(&globe.frustum(), &Volume::EVERYWHERE)
                .is_some_and(|seen| seen.error.is_infinite())
        );
    }

    #[test]
    fn a_focus_box_across_the_antimeridian_meets_what_is_on_either_side() {
        let focus = Focus {
            west: 179.9,
            south: -17.0,
            east: 180.1,
            north: -16.0,
            bottom: -100.0,
            top: 100.0,
        };

        assert!(focus.meets(&sphere(179.95, -16.5, 100.0), &Body::EARTH));
        assert!(focus.meets(&sphere(-179.95, -16.5, 100.0), &Body::EARTH));
        assert!(!focus.meets(&sphere(-179.5, -16.5, 100.0), &Body::EARTH));
    }

    #[test]
    fn the_nodes_of_a_focus_box_come_first_in_view_or_not() {
        let view = view(15.0, 0.0);
        let volumes = [sphere(3.06, 50.63, 100.0), sphere(3.6, 50.63, 100.0)];
        let mut tree = SpatialTree::<()>::new(DVec3::ZERO);
        let node = |key| isard_graphic_engine::spatial::Node {
            key,
            bounds: [0.0; 4],
            error: 8.0,
            flags: 0,
        };

        tree.set_roots(&[node(0), node(1)]);

        let focus = Focus {
            west: 3.59,
            south: 50.62,
            east: 3.61,
            north: 50.64,
            bottom: 0.0,
            top: 100.0,
        };
        let measured = StreamedVolumes::new(&view, Some(focus), |key| &volumes[key as usize]);
        let in_view = streaming::View::measure(&measured, &tree, 0).unwrap();
        let focused = streaming::View::measure(&measured, &tree, 1).unwrap();

        assert!(focused.error.is_infinite() && focused.priority < in_view.priority);
        assert!(in_view.priority < 0.0 && (in_view.priority + in_view.error).abs() < 1e-9);
    }

    #[test]
    fn foveal_nodes_in_the_middle_of_the_screen_come_before_those_at_its_edge() {
        // Two nodes of the same size seen at about the same distance, one in the middle of a view looking down, the
        // other near its edge
        let view = view(15.0, 0.0);
        let volumes = [sphere(3.06, 50.63, 10.0), sphere(3.064, 50.63, 10.0)];
        let mut tree = SpatialTree::<()>::new(DVec3::ZERO);
        let node = |key| isard_graphic_engine::spatial::Node {
            key,
            bounds: [0.0; 4],
            error: 8.0,
            flags: 0,
        };

        tree.set_roots(&[node(0), node(1)]);

        // The volumes computed by value, as a source of volumes not held does
        let measured = StreamedVolumes::new(&view, None, |key| volumes[key as usize]).foveal();
        let middle = streaming::View::measure(&measured, &tree, 0).unwrap();
        let edge = streaming::View::measure(&measured, &tree, 1).unwrap();

        assert!(middle.priority < edge.priority, "{middle:?} {edge:?}");
        assert!((middle.priority + middle.error).abs() < 1e-6 * middle.error);
        assert!(edge.priority > -edge.error);
    }
}
