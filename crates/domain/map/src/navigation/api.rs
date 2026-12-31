//! The map's camera methods of the public API (`map.setCamera`, `flyTo`, `fitBounds`…), declared once for every
//! binding: each one the engine's call behind it, which takes the page's values as they are (`CameraTarget`, the
//! options) and moves the camera through the navigation. Never compiled: wasm-facade reads it (`wasm-facade.toml`),
//! isard's TypeScript target writes the methods into `GeoMap`'s generated base (`generated/map.ts`) and the structs
//! below (`Camera`, `FlyToOptions`…) as TypeScript interfaces (`generated/types.ts`, which the engine's declarations
//! import); a `keywords` struct's fields are also the Python methods' keywords.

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
    fn set_camera(#[api(ts = "CameraTarget")] camera: Camera) {}

    /// Animated move to a camera: over `duration` milliseconds (or the options), ease-out by default, the bearing
    /// turning the shortest way round; the destination's tiles load during the move (as Cesium does)
    #[api(engine = "easeTo")]
    fn ease_to(
        #[api(ts = "CameraMove")] camera: Camera,
        #[api(ts = "number | AnimationOptions", optional)] options: AnimationOptions,
    ) {
    }

    /// Flight to a camera that zooms out on its way and back in (van Wijk and Nuij's optimal path, as MapLibre's
    /// `flyTo`): long moves stay readable. Pitch and bearing follow the progress
    #[api(engine = "flyTo")]
    fn fly_to(#[api(ts = "CameraMove")] camera: Camera, #[api(ts = "FlyToOptions", optional)] options: FlyToOptions) {}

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

    /// Longitudes and latitudes the view covers on the ground: `[west, south, east, north]`. Across the antimeridian
    /// they go past ±180° (`[170, -10, 190, 10]`), so that west stays less than east; every longitude (-180 to 180) for a
    /// view of more than the world or with a pole in it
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
    #[api(engine = "setFirstPerson", component = "FirstPerson")]
    fn set_first_person(#[api(ts = "FirstPersonView | undefined")] view: FirstPersonView) {}

    /// Screen point (CSS pixels) of a position on the ground (the relief), or `height` metres above it, undefined
    /// behind the camera
    #[api(engine = "project", returns = "Point | undefined")]
    fn project(
        #[api(ts = "LonLat", py = "Sequence[float]", spread)] lon_lat: LonLat,
        #[api(ts = "number", py = "float", default = "0")] height: f64,
    ) {
    }

    /// Position under a screen point (CSS pixels), undefined above the horizon
    #[api(engine = "ground", returns = "LonLat | undefined")]
    fn unproject(#[api(ts = "Point", py = "Sequence[float]", spread)] point: Point) {}

    /// The height above the relief, in metres, of the top of what stands at a position: a roof, a mesh, 0 on the bare
    /// ground; undefined where nothing of the last frame is there, or until measured: the scene is drawn looking down
    /// at it after a frame and read back a frame or two later, the answer kept and measured again every 250 ms at most
    /// (ask again on the next `render` event)
    #[api(engine = "surfaceAt", returns = "number | undefined")]
    fn surface_at(#[api(ts = "LonLat", py = "Sequence[float]", spread)] lon_lat: LonLat) {}

    /// What is drawn under a screen point (CSS pixels), on the relief or standing on it (a roof, a wall, a mesh): its
    /// position and its height above the relief, in metres; undefined where nothing was drawn. Read from the last copy
    /// of the scene's depth (taken once the camera stops, a pixel every 4 CSS pixels): at once, without waiting for the
    /// GPU
    #[api(
        engine = "surface",
        returns = "{ lonLat: LonLat; height: number } | undefined",
        convert = "surfaceHit"
    )]
    fn pick_surface(#[api(ts = "Point", py = "Sequence[float]", spread)] point: Point) {}
}

/// Camera, with the conventions of `MapLibre` (the methods take a `CameraTarget`: what is left out stays; in Python
/// its fields are keywords, `m.fly_to(center, zoom=16)`). `py_default`: the Python widget's start view (`Map()`, all of
/// France), not the TypeScript map's default
#[api(keywords)]
pub struct Camera {
    /// Longitude and latitude (degrees)
    #[api(
        attribute,
        py = "Sequence[float]",
        py_default = "(2.35, 46.6)",
        ts = "[lon: number, lat: number]"
    )]
    pub center: [f64; 2],
    /// Zoom level
    #[api(required, attribute, py_default = "5")]
    pub zoom: Option<f64>,
    /// Degrees from straight down, 0 to the map's `maxPitch`
    #[api(required, attribute, py_default = "0")]
    pub pitch: Option<f64>,
    /// Degrees clockwise from north
    #[api(required, attribute, py_default = "0")]
    pub bearing: Option<f64>,
}

/// The center a camera is asked for, in degrees: a pair, longitude first, or an object as `MapLibre`'s
#[api(alias = "[lon: number, lat: number] | { lng: number; lat: number } | { lon: number; lat: number }")]
pub struct CameraCenter {}

/// The camera asked for: what is left out stays as it is
#[api(interface)]
pub struct CameraTarget {
    /// Where it looks (degrees)
    pub center: Option<CameraCenter>,
    /// Zoom level
    pub zoom: Option<f64>,
    /// Degrees from straight down, 0 to the map's `maxPitch`
    pub pitch: Option<f64>,
    /// Degrees clockwise from north
    pub bearing: Option<f64>,
}

/// A camera to move to and how, in one object as `MapLibre`'s (`flyTo({ center, zoom, duration })`); the options are
/// read there when they are not given apart. `curve` and `speed` are a flight's (`flyTo`)
#[api(interface)]
pub struct CameraMove {
    #[api(flatten)]
    pub target: CameraTarget,
    #[api(flatten)]
    pub flight: FlyToOptions,
}

/// Animation of a camera move
#[api(keywords)]
pub struct AnimationOptions {
    /// Milliseconds
    pub duration: Option<f64>,
    /// Progress over time, both 0 to 1: a page's function, not Python's (sampled at once by the
    /// engine; what it throws the move throws, and a progress that is no number is an error)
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
    /// Average speed when `duration` is not given, as `MapLibre`'s `speed`: `speed` × `curve` screens per second
    /// (default 1.2, about 1.7 screens per second)
    pub speed: Option<f64>,
}

/// How a box is framed
#[api(keywords)]
pub struct FitBoundsOptions {
    #[api(flatten)]
    pub flight: FlyToOptions,
    /// Room left around the box, CSS pixels: one for all sides, or each (`top`, `right`, `bottom`, `left`, none on
    /// a side left out); default 40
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

/// What the camera does not go through (`GeoMapOptions.collisions`)
#[api(interface)]
pub struct Collisions {
    /// The eye kept above the relief (default true): tilted towards a hill or zoomed in close on a slope, the
    /// camera's pitch is lowered, towards looking straight down, the point it looks at kept, rather than go under it
    /// (as Cesium does for a camera locked on a target). Without relief,
    /// the plane at sea level is never crossed anyway
    pub ground: Option<bool>,
    /// The eye kept before the buildings (default false): 3D Tiles, extrusions, models, whatever stands between it
    /// and the point it looks at, measured along that line after each frame (a frame or two late). An eye among them
    /// (under the roofs round it, or just over them) comes in along its line to stand before the wall, its pitch and
    /// bearing kept, as a game's camera following a character: following a vehicle down a street (`follow`), it stays
    /// in the street rather than over the roofs. An eye high over them stays, whatever hides the point it looks at. A
    /// camera the application sets keeps its zoom (`getCamera`), the next frames drawn from it again; a street-level
    /// view is left alone
    pub buildings: Option<bool>,
    /// The eye's least height above the relief and the buildings, metres (default 2); never less than its near
    /// plane's distance, which would cut them
    pub clearance: Option<f64>,
}

/// The camera's gestures (`GeoMapOptions.gestures`, `GeoMap.setGestures`), as iTowns' and `MapLibre`'s controls are
/// set: each one on or off (all on by default), their speeds (1 by default)
#[api(interface)]
pub struct Gestures {
    /// A drag moves the map
    pub drag_pan: Option<bool>,
    /// A drag with the right button, Ctrl or Shift turns and tilts it
    pub drag_rotate: Option<bool>,
    /// That turn goes around what is under the pointer where it starts, a roof or a mesh as the relief; false: around
    /// the screen center
    pub rotate_around_pointer: Option<bool>,
    /// The wheel and the touchpad zoom (off: the page scrolls over the map)
    pub scroll_zoom: Option<bool>,
    /// A double click zooms in (Shift: out); off while a drawing takes double clicks
    pub double_click_zoom: Option<bool>,
    /// Two fingers pinch, turn and tilt
    pub touch: Option<bool>,
    /// The keys, once the map has the focus (it is reached with Tab): arrows pan, Shift + arrows rotate and tilt, +
    /// and - zoom (Shift: two levels), 0 faces north and levels the view; at street level (`setFirstPerson`), the
    /// arrows turn the eye and W, A, S, D (Z, Q, S, D on an AZERTY keyboard: the keys' places) fly it forward, left,
    /// back and right, E and Q (A on AZERTY) up and down, Shift four times as fast
    pub keyboard: Option<bool>,
    /// A pan keeps going on release, slowing down
    pub inertia: Option<bool>,
    /// How fast the wheel zooms (multiplier)
    pub zoom_speed: Option<f64>,
    /// How fast a drag turns and tilts (multiplier)
    pub rotate_speed: Option<f64>,
    /// How fast the eye flies at street level: metres a second at 10 m above the ground, more as it rises
    /// (multiplier; default 1: 10 m/s there)
    pub fly_speed: Option<f64>,
}

/// How the camera follows a model's instance (`GeoMap.follow`)
#[api(interface)]
pub struct FollowOptions {
    /// The zoom it follows at (default the camera's)
    pub zoom: Option<f64>,
    /// Its pitch (default the camera's)
    pub pitch: Option<f64>,
    /// Turned with the instance, from behind it (default true); false: the camera's bearing kept, the instance in
    /// the center
    pub turn: Option<bool>,
}

/// The map's events of its camera
#[api(events, host = "GeoMap")]
pub enum CameraEvents {
    /// The camera started moving (a gesture, an animation or `setCamera`)
    Movestart(Camera),
    /// The camera moved
    Move(Camera),
    /// The camera stopped: no gesture held, no animation running
    Moveend(Camera),
}
