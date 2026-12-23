//! The map's settings, its methods of time (`map.setTime`, `play`, `setSun`…) and its description's keys in the
//! public API, declared once for every binding. Never compiled: wasm-facade reads it (`wasm-facade.toml`). A method's
//! `map = "<jsName>"` is the call of the map module's object behind it (`MapModel`, `bindings/map`), which keeps the
//! map across the page's engines; `option` the map's option that the bindings take again through it (`<isard-map>`'s
//! attribute, `<IsardMap>`'s prop).

/// The color behind the map, as the map keeps it (its `settings`)
#[api(settings)]
pub struct MapSettings {
    /// Color behind the map (sky of tilted flat views), a CSS color (default `#f2f2f0`; black off the Earth)
    #[api(
        store = "background",
        convert = "rgb",
        engine = "setBackground",
        spread = "background"
    )]
    pub background: Color,
}

/// `GeoMap`'s time and sun
#[api(class, map_methods)]
impl TimeMethods {
    /// The map's time: what the layers that follow it show (rasters by `{time}`, features and 3D Tiles by their dates,
    /// winds and the sun with `clock`), held within the clock's range when it has one; a `'time'` event
    #[api(map = "setTime", option = "time")]
    fn set_time(#[api(ts = "Date | number", py = "Any")] time: f64) {}

    /// The map's time
    #[api(map = "time", returns = "Date")]
    fn get_time() {}

    /// Runs the map's clock: from its time, at `speed` over `range` (from its start when the time is past it), looping
    /// unless `loop: false`; a `'time'` event a frame
    #[api(map = "play")]
    fn play(#[api(ts = "ClockOptions", optional)] options: ClockOptions) {}

    /// Stops the map's clock where it is
    #[api(map = "pause")]
    fn pause() {}

    /// The map's clock runs (`play`)
    #[api(map = "playing", returns = "boolean")]
    fn is_playing() {}

    /// How the map's clock runs (`play`, `setClock`): its speed, its range, its looping, the steps it runs through
    #[api(
        map = "clock",
        returns = "{ speed: number; range: [Date, Date] | undefined; loop: boolean; steps: Date[]; hold: number }"
    )]
    fn get_clock() {}

    /// Sets how the map's clock runs without starting or stopping it
    #[api(map = "setClock")]
    fn set_clock(#[api(ts = "ClockOptions")] options: ClockOptions) {}

    /// The sun casting shadows: the buildings, trees, models, 3D Tiles and the relief shade the ground and one
    /// another, the walls turned away from it are in their own shade; the labels stay over them. The sun stands where
    /// it is at `date` over the map's center (now by default), or at `azimuth` and `altitude`. As it sets the night
    /// falls (`night` to set it by hand): the scene tinted in its blue, the windows of the buildings and the streets of
    /// `vectors()` lit, the labels light on dark.
    /// The shadows cover the ground around the view's center, fading out away from it, and cost two more depth passes
    /// of the solid scene each frame. Undefined removes them
    #[api(map = "setSun", option = "sun")]
    fn set_sun(#[api(ts = "SunOptions | undefined")] options: SunOptions) {}
}

/// The sun of the map (`setSun`)
#[api(keywords)]
pub struct SunOptions {
    /// The time: the sun where it stands then over the map's center (default now, unless `azimuth` and `altitude`)
    #[api(ts = "Date", py = "Any")]
    pub date: Option<f64>,
    /// The sun at the map's time (`setTime`), following it as it runs (`play`), rather than at `date`
    pub clock: Option<bool>,
    /// Degrees clockwise from north, with `altitude`: the sun placed by hand
    pub azimuth: Option<f64>,
    /// Degrees above the horizon; at or under it, no shadows
    pub altitude: Option<f64>,
    /// How dark the shadows are, 0 to 1 (default 0.35)
    pub opacity: Option<f64>,
    /// How dark the night is, 0 to 1: the scene tinted in its blue, the windows of the buildings and the streets of
    /// `vectors()` lit, the labels light on dark. By default from the sun's altitude: falling from 6° above the horizon
    /// to 6° under it
    pub night: Option<f64>,
}

/// How the map's clock runs (`GeoMap.play`)
#[api(keywords)]
pub struct ClockOptions {
    /// The map's milliseconds a millisecond of the page: 3600 an hour a second (default 1, or the one set before)
    pub speed: Option<f64>,
    /// The times it runs between, and the times `setTime` is held within (default none, or the one set before)
    #[api(ts = "[start: Date | number, end: Date | number]", py = "Sequence[Any]")]
    pub range: Option<[f64; 2]>,
    /// At the end of the range, it starts again from its start rather than stopping (default true)
    #[api(name = "loop")]
    pub looping: Option<bool>,
    /// Times it steps through one after the other, each held `hold` milliseconds of the page, in place of running at
    /// its speed: a series of irregular dates (photos of 1950, 2000, 2006…) shown each in turn, not years of nothing
    /// between them. Its range is from the first to the last unless one is given; `[]` runs at its speed again
    #[api(ts = "readonly (Date | number)[]", py = "Sequence[Any]")]
    pub steps: Option<Vec<f64>>,
    /// Milliseconds of the page each step is held (default 1500)
    pub hold: Option<f64>,
}

/// The map's events of its time
#[api(events, host = "GeoMap")]
pub enum TimeEvents {
    /// The map's time changed (`setTime`, once a frame while it runs), or its clock started or stopped (`play`,
    /// `pause`)
    #[api(ts = "{ time: Date; playing: boolean }")]
    Time(TimeEvent),
}

/// The keys of a map's description (`map.toSpec`, `map.setSpec`), in the order of the SDK's `MapDescription`, whose
/// JSON Schema is made from it: the scene's settings, the camera, the layers, the controls. A declaration only: what
/// changes from one description to the next is found by the page (`map/description-state.ts`) until the layers' and
/// the scene's options are held in Rust
#[api(description)]
pub enum DescriptionKey {
    /// The preset whose settings the description's own complete
    Preset,
    /// The body the map is drawn on
    Body,
    /// The camera's center
    Center,
    /// The camera's zoom
    Zoom,
    /// The camera's pitch
    Pitch,
    /// The camera's bearing
    Bearing,
    /// The projection
    Projection,
    /// The basemap
    Basemap,
    /// The basemap's hillshade
    Hillshade,
    /// The relief
    Terrain,
    /// The atmosphere
    Atmosphere,
    /// The sky
    Sky,
    /// The color behind the map
    Background,
    /// The sun casting shadows
    Sun,
    /// The quality settings
    Quality,
    /// When the tiles are loaded
    Loading,
    /// The frame rate aimed at
    TargetFrameRate,
    /// The lowest zoom
    MinZoom,
    /// The highest zoom
    MaxZoom,
    /// The highest pitch
    MaxPitch,
    /// What the camera does not go through
    Collisions,
    /// The orthographic view
    Orthographic,
    /// The layers, from the bottom up
    Layers,
    /// The controls
    Controls,
}

/// How tiles load and show. 'immediate' (default): everything visible loads, tiles show as soon as they arrive.
/// 'smooth': during flights the levels flown through are skipped, off-center tiles wait while the camera moves, tiles
/// fade in (a 3D Tiles tile and the one it replaces cross-faded, dithered); fewer downloads, for slow networks or
/// GPUs. The 3D Tiles skip the levels flown through in either mode: during a flight (`flyTo`, `easeTo`) only the
/// tiles nothing covers yet and the destination's load.
#[api(union, rename_all = "lowercase")]
pub enum LoadingMode {
    /// Everything visible loads, tiles show as soon as they arrive
    Immediate,
    /// Fewer downloads while the camera moves, tiles fading in
    Smooth,
}

/// A level of the map's quality (`GeoMapOptions.quality`)
#[api(union, rename_all = "lowercase")]
pub enum Quality {
    /// All of it
    High,
    /// At most 1.5 device pixels a CSS pixel, the 3D Tiles coarser far away
    Medium,
    /// One device pixel a CSS pixel, no sun's shadows, the 3D Tiles coarser still
    Low,
}

/// A body to draw the map on, other than the named ones (`CelestialBody`)
#[api(interface)]
pub struct BodyOptions {
    /// Equatorial radius, metres
    pub radius: f64,
    /// Flattening of its ellipsoid, 0 for a sphere (default 0)
    pub flattening: Option<f64>,
    /// An atmosphere: its halo around the globe, true for the Earth's light blue, or a CSS color (its alpha the
    /// halo's strength) (default false)
    #[api(ts = "boolean | string")]
    pub atmosphere: Option<String>,
    /// Color of the globe where no tile covers it (past the Web Mercator latitudes, 85°), a CSS color (default
    /// `#808080`)
    pub color: Option<String>,
    /// Lowest and highest altitudes of its ground, metres around the ellipsoid: what its relief may raise into view
    /// (default ±1 % of the radius)
    #[api(ts = "[lowest: number, highest: number]")]
    pub relief: Option<[f64; 2]>,
}

/// Sky, horizon and fog over the plane, with the names and meanings of `MapLibre`'s `setSky`
#[api(interface)]
pub struct AtmosphereOptions {
    /// A CSS color (default `#9cc7ec`)
    pub sky_color: Option<String>,
    /// (default `#e8f1f8`)
    pub horizon_color: Option<String>,
    /// (default `#f2f5f8`)
    pub fog_color: Option<String>,
    /// Blend from the horizon to the sky color, share of the field of view above the horizon, 0-1 (default 0.6)
    pub sky_horizon_blend: Option<f64>,
    /// Blend from the horizon to the fog color below the horizon, 0-1 (default 0.7)
    pub horizon_fog_blend: Option<f64>,
    /// Share of the distance to the far plane over which the ground fades into the fog, 0-1 (default 0.4)
    pub fog_ground_blend: Option<f64>,
}
