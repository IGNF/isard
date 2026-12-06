//! The map's camera methods of the public API (`map.setCamera`, `flyTo`, `fitBounds`…), declared once for every
//! binding: each one the engine's call behind it, which takes the page's values as they are (`Partial<Camera>`, the
//! options) and moves the camera through the navigation. Never compiled: wasm-facade reads it (`wasm-facade.toml`),
//! isard's TypeScript target writes the methods into `GeoMap`'s generated base (`map.api.ts`) and the structs below
//! (`Camera`, `FlyToOptions`…) as TypeScript interfaces (`types.api.ts`, which the engine's declarations import);
//! a `keywords` struct's fields are also the Python methods' keywords.

/// `GeoMap`'s camera
#[api(class, map_methods)]
impl CameraMethods {
    /// The camera as set or moved: center (degrees), zoom, pitch and bearing (degrees); while the collisions hold it
    /// off what is in the way, the pitch and zoom asked for
    #[api(engine = "camera", returns = "Camera")]
    fn get_camera() {}

    /// Puts the camera at once where `camera` says, what it leaves out kept: stops a flight, leaves a street-level
    /// view, and the camera keeps this center as the relief comes in
    #[api(engine = "setCamera")]
    fn set_camera(#[api(ts = "Partial<Camera>")] camera: Camera) {}

    /// Animated move to a camera: over `duration` milliseconds (or the options), ease-out by default, the bearing
    /// turning the shortest way round; the destination's tiles load during the move (as Cesium does)
    #[api(engine = "easeTo")]
    fn ease_to(
        #[api(ts = "Partial<Camera>")] camera: Camera,
        #[api(ts = "number | AnimationOptions", optional)] options: AnimationOptions,
    ) {
    }

    /// Flight to a camera that zooms out on its way and back in (van Wijk and Nuij's optimal path, as MapLibre's
    /// `flyTo`): long moves stay readable. Pitch and bearing follow the progress
    #[api(engine = "flyTo")]
    fn fly_to(
        #[api(ts = "Partial<Camera>")] camera: Camera,
        #[api(ts = "FlyToOptions", optional)] options: FlyToOptions,
    ) {
    }

    /// Moves the camera to frame a box: a ground box (`[west, south, east, north]`), or a box in space (a building, a
    /// pipe underground: `{ bounds, bottom, top }`, altitudes in metres), all its corners within the canvas less the
    /// padding, at the pitch and bearing given (default the current ones); an ease, a flight with `fly`, a jump with
    /// `duration: 0`. Throws for a box that is not one (west past east, south past north)
    #[api(engine = "fitBounds")]
    fn fit_bounds(
        #[api(ts = "FitBox | FitBox['bounds']")] fit: FitBox,
        #[api(ts = "FitBoundsOptions", optional)] options: FitBoundsOptions,
    ) {
    }

    /// Longitudes and latitudes the view covers on the ground: `[west, south, east, north]`
    #[api(
        engine = "bounds",
        returns = "[west: number, south: number, east: number, north: number]"
    )]
    fn get_bounds() {}

    /// The street-level eye, if the camera is one (`setFirstPerson`)
    #[api(engine = "getFirstPerson", returns = "Required<FirstPersonView> | undefined")]
    fn get_first_person() {}

    /// Puts the camera at street level: an eye `height` metres above the ground, looking `bearing` and `pitch`, the
    /// drag turning it around (the wheel narrows or widens its field of view); undefined gives back the camera turning
    /// around a point, above where the eye stood, facing the same way
    #[api(engine = "setFirstPerson")]
    fn set_first_person(#[api(ts = "FirstPersonView | undefined")] view: FirstPersonView) {}
}

/// Camera, with the conventions of `MapLibre` (the methods take a `Partial<Camera>`: what is left out stays; in Python
/// its fields are keywords, `m.fly_to(center, zoom=16)`)
#[api(keywords)]
pub struct Camera {
    /// Longitude and latitude (degrees)
    #[api(py = "Sequence[float]", ts = "[lon: number, lat: number]")]
    pub center: [f64; 2],
    /// Zoom level
    #[api(required)]
    pub zoom: Option<f64>,
    /// Degrees from straight down, 0 to the map's `maxPitch`
    #[api(required)]
    pub pitch: Option<f64>,
    /// Degrees clockwise from north
    #[api(required)]
    pub bearing: Option<f64>,
}

/// Animation of a camera move
#[api(keywords)]
pub struct AnimationOptions {
    /// Milliseconds
    pub duration: Option<f64>,
    /// Progress over time, both 0 to 1: a page's function, not Python's (sampled at once by the engine)
    #[api(python = false, ts = "(t: number) => number")]
    pub easing: Option<Page>,
}

/// A box to frame (`fitBounds`): on the ground, or in space from a bottom to a top altitude
#[api(interface)]
pub struct FitBox {
    /// Longitudes and latitudes: west, south, east, north (degrees)
    #[api(ts = "[west: number, south: number, east: number, north: number]")]
    pub bounds: [f64; 4],
    /// Metres above the ellipsoid (default 0)
    pub bottom: Option<f64>,
    /// Metres above the ellipsoid (default `bottom`): a building's roof, a pipe's top
    pub top: Option<f64>,
}

/// How a flight goes
#[api(keywords)]
pub struct FlyToOptions {
    #[api(flatten)]
    pub animation: AnimationOptions,
    /// How far the flight zooms out on its way, as `MapLibre`'s `curve` (default 1.42)
    pub curve: Option<f64>,
    /// Average speed in screens per second when `duration` is not given (default 1.2)
    pub speed: Option<f64>,
}

/// How a box is framed
#[api(keywords)]
pub struct FitBoundsOptions {
    #[api(flatten)]
    pub flight: FlyToOptions,
    /// Room left around the box, CSS pixels: one for all sides, or each (`top`, `right`, `bottom`, `left`; default 40)
    #[api(
        py = "float | dict[str, float]",
        ts = "number | { top?: number; right?: number; bottom?: number; left?: number }"
    )]
    pub padding: Option<f64>,
    /// The camera's pitch there, degrees (default the current one)
    pub pitch: Option<f64>,
    /// The camera's bearing there, degrees (default the current one)
    pub bearing: Option<f64>,
    /// The closest zoom, for a small box (default the map's)
    pub max_zoom: Option<f64>,
    /// A flight zooming out on its way (`flyTo`, a far box), else an ease (`easeTo`); `duration=0` jumps
    pub fly: Option<bool>,
}

/// An eye standing at street level (`setFirstPerson`)
#[api(keywords)]
pub struct FirstPersonView {
    /// Where it stands: longitude and latitude (degrees)
    #[api(py = "Sequence[float]", ts = "[lon: number, lat: number]")]
    pub lon_lat: [f64; 2],
    /// Metres above the ground (default 1.7)
    pub height: Option<f64>,
    /// Degrees clockwise from north it looks to
    #[api(required)]
    pub bearing: Option<f64>,
    /// Degrees from straight down: 90 level (the default), 180 straight up; 1 to 179
    pub pitch: Option<f64>,
    /// Vertical field of view, degrees (default 75; 10 to 140)
    pub fov: Option<f64>,
}

/// The camera's limits, as the map keeps them (its `settings`)
#[api(settings)]
pub struct CameraLimits {
    /// Lowest zoom the camera goes down to (default 0)
    #[api(
        default = "0",
        store = "zoomRange[0]",
        engine = "setZoomRange",
        spread = "zoomRange",
        getter
    )]
    pub min_zoom: f64,
    /// Highest zoom the camera goes up to (default 22)
    #[api(
        default = "22",
        store = "zoomRange[1]",
        engine = "setZoomRange",
        spread = "zoomRange",
        getter
    )]
    pub max_zoom: f64,
    /// Highest pitch, degrees, up to 85 (default 70)
    #[api(default = "70", store = "maxPitch", engine = "setMaxPitch", getter)]
    pub max_pitch: f64,
}
