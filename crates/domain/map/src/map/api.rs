//! The map's settings (sent again to each new engine), its methods of time (`map.setTime`, `play`, `setSun`…) and its
//! description's keys in the public API, declared once for every binding. Never compiled: wasm-facade reads it
//! (`wasm-facade.toml`). A method's `map = "<jsName>"` is the call of the map module's object behind it (`MapModel`,
//! `bindings/map`), which keeps the map across the page's engines; `option` the map's option that the bindings take
//! again through it (`<isard-map>`'s attribute, `<IsardMap>`'s prop).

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
    /// Seen through parallel rays (an orthographic projection): a top view or a section without vanishing lines, at the
    /// scale the perspective has at the center (default false); on the plane only, the globe in perspective
    #[api(
        store = "orthographic",
        engine = "setOrthographic",
        default = "false",
        attribute = false
    )]
    pub orthographic: bool,
    /// Space behind the globe: stars and atmosphere halo, fading out as the globe turns flat (default true)
    #[api(store = "sky", engine = "setSky", default = "true", attribute = false)]
    pub sky: bool,
    /// Sky over the plane, seen when the camera is tilted towards the horizon, and the fog the ground fades into
    /// (`MapLibre`'s `setSky`); default none: the background color; undefined removes them
    #[api(
        store = "atmosphere",
        engine = "setAtmosphere",
        ts = "AtmosphereOptions | undefined",
        py = "dict[str, Any] | None",
        attribute = false
    )]
    pub atmosphere: Option<AtmosphereOptions>,
    /// How tiles load and show (`LoadingMode`, default 'immediate')
    #[api(
        store = "loading",
        engine = "setImmediateLoading",
        args = "immediateLoading",
        default = "'immediate'",
        attribute = false
    )]
    pub loading: LoadingMode,
    /// What the camera does not go through (`Collisions`), the defaults for what is left out: the relief, 2 m above
    /// it (`{}`)
    #[api(
        store = "collisions",
        convert = "collisionSettings",
        engine = "setCollisions",
        args = "collisionArgs",
        default = "{}",
        attribute = false
    )]
    pub collisions: Collisions,
    /// The globe, Web Mercator's plane (`'mercator'`) or a projected CRS's (`'EPSG:2154'`…), default 'globe'
    #[api(
        store = "projection",
        engine = "setProjection",
        args = "projectionArgs",
        default = "'globe'"
    )]
    pub projection: Projection,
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

/// `GeoMap`'s quality and frame rate (`isard_graphic_engine::streaming::quality`, the map module's `MapModel`)
#[api(class, map_methods)]
impl QualityMethods {
    /// The map's quality: `'high'`, `'medium'` or `'low'` (as `GeoMapOptions.quality` says; `'auto'` the level it
    /// stepped down to)
    #[api(map = "quality", returns = "Quality")]
    fn get_quality() {}

    /// Sets the map's quality (`GeoMapOptions.quality`); `'auto'` starts again from `'high'`
    #[api(send = "sendQuality")]
    fn set_quality(#[api(ts = "Quality | 'auto'", py = "str")] quality: Page) {}

    /// The frames a second the map draws at most (`GeoMapOptions.targetFrameRate`); undefined: the display's rate
    #[api(send = "sendTargetFrameRate")]
    fn set_target_frame_rate(#[api(ts = "number | undefined", py = "float | None")] rate: f64) {}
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
    /// The map's milliseconds a millisecond of the page: 3600 an hour a second (default 1, or the one set before);
    /// below 0 the time runs backwards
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
/// changes from one description to the next is found by the page (`map/description-state.ts`), which
/// holds the layers' options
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
    /// The map's time
    Time,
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

/// Sky, horizon and fog over the plane, with the names and meanings of `MapLibre`'s `setSky`. The defaults are isard's
/// own, paler and with less fog than `MapLibre`'s, given beside them
#[api(interface)]
pub struct AtmosphereOptions {
    /// A CSS color (default `#9cc7ec`; `MapLibre`'s: `#88C6FC`)
    pub sky_color: Option<String>,
    /// (default `#e8f1f8`; `MapLibre`'s: `#ffffff`)
    pub horizon_color: Option<String>,
    /// (default `#f2f5f8`; `MapLibre`'s: `#ffffff`)
    pub fog_color: Option<String>,
    /// Blend from the horizon to the sky color, share of the field of view above the horizon, 0-1 (default 0.6;
    /// `MapLibre`'s: 0.8)
    pub sky_horizon_blend: Option<f64>,
    /// Blend from the horizon to the fog color below the horizon, 0-1: the higher, the slower (default 0.7). isard's
    /// own meaning: `MapLibre`'s mixes the two colors
    pub horizon_fog_blend: Option<f64>,
    /// Where the ground's fog starts, from the eye (0) to the far plane (1: no fog), the way
    /// `MapLibre`'s goes, whose 0 is the map's center (default 0.6)
    pub fog_ground_blend: Option<f64>,
}

/// A position on the map's canvas, CSS pixels from its top left corner
#[api(alias = "[x: number, y: number]")]
pub struct Point {
    /// From the left
    pub x: f64,
    /// From the top
    pub y: f64,
}

/// The named basemaps. OpenFreeMap's vector styles, OpenStreetMap data worldwide, their labels above the other layers:
/// `osm-positron` (light grey, quiet: data over it reads first), `osm-liberty` and `osm-bright` (in colour), `osm-dark`
/// (near black: bright data over it, a wind's particles, lights). The
/// Géoplateforme's (IGN, France): rasters (`ign-plan`, `ign-plan-grey`, `ign-ortho`, the aerial photographs) or vector
/// tiles with their labels (`ign-plan-vector`, `ign-plan-grey-vector`, the PLAN.IGN styles).
#[api(union, rename_all = "kebab-case")]
pub enum BasemapName {
    /// OpenFreeMap's light grey style
    OsmPositron,
    /// OpenFreeMap's style in colour, as OpenStreetMap's
    OsmLiberty,
    /// OpenFreeMap's bright style in colour
    OsmBright,
    /// OpenFreeMap's near black style
    OsmDark,
    /// The Géoplateforme's PLAN.IGN raster
    IgnPlan,
    /// The Géoplateforme's PLAN.IGN raster in grey
    IgnPlanGrey,
    /// The Géoplateforme's aerial photographs
    IgnOrtho,
    /// The Géoplateforme's PLAN.IGN vector tiles with their labels
    IgnPlanVector,
    /// The Géoplateforme's PLAN.IGN vector tiles in grey
    IgnPlanGreyVector,
    /// No basemap
    None,
}

/// A basemap by name (see `BasemapName`)
#[api(union)]
pub enum Basemap {
    /// One of the named basemaps
    Named(BasemapName),
}

/// A conic conformal projection of France the map can be drawn flat in: Lambert-93, the CC zones
#[api(union)]
pub enum ConicProjection {
    /// Lambert-93
    #[api(ts = "'EPSG:2154'")]
    Lambert93,
    /// The conic conformal zone 1 (CC42)
    #[api(ts = "'EPSG:3942'")]
    Cc42,
    /// CC43
    #[api(ts = "'EPSG:3943'")]
    Cc43,
    /// CC44
    #[api(ts = "'EPSG:3944'")]
    Cc44,
    /// CC45
    #[api(ts = "'EPSG:3945'")]
    Cc45,
    /// CC46
    #[api(ts = "'EPSG:3946'")]
    Cc46,
    /// CC47
    #[api(ts = "'EPSG:3947'")]
    Cc47,
    /// CC48
    #[api(ts = "'EPSG:3948'")]
    Cc48,
    /// CC49
    #[api(ts = "'EPSG:3949'")]
    Cc49,
    /// CC50
    #[api(ts = "'EPSG:3950'")]
    Cc50,
}

/// A transverse Mercator projection the map can be drawn flat in: the UTM zones of WGS 84 (EPSG:32601 to 32660 north,
/// 32701 to 32760 south) and of ETRS89 (25828 to 25838), the French overseas territories' grids: the Antilles (RGAF09,
/// EPSG:5490), French Guiana (RGFG95, 2972), Réunion (RGR92, 2975), Mayotte (RGM04, 4471), Saint Pierre and Miquelon
/// (RGSPM06, 4467)
#[api(union)]
pub enum TransverseProjection {
    /// The Antilles (RGAF09, UTM 20 N)
    #[api(ts = "'EPSG:5490'")]
    Antilles,
    /// French Guiana (RGFG95, UTM 22 N)
    #[api(ts = "'EPSG:2972'")]
    Guiana,
    /// Réunion (RGR92, UTM 40 S)
    #[api(ts = "'EPSG:2975'")]
    Reunion,
    /// Mayotte (RGM04, UTM 38 S)
    #[api(ts = "'EPSG:4471'")]
    Mayotte,
    /// Saint Pierre and Miquelon (RGSPM06, UTM 21 N)
    #[api(ts = "'EPSG:4467'")]
    SaintPierreAndMiquelon,
    /// A UTM zone of WGS 84, north: its number after 326
    #[api(ts = "`EPSG:326${number}`")]
    UtmNorth,
    /// A UTM zone of WGS 84, south: its number after 327
    #[api(ts = "`EPSG:327${number}`")]
    UtmSouth,
    /// A UTM zone of ETRS89: its number after 258
    #[api(ts = "`EPSG:258${number}`")]
    UtmEtrs89,
}

/// A polar stereographic projection the map can be drawn flat in: NSIDC's north (EPSG:3413), the Arctic's (3995), the
/// Antarctic's (3031), the Universal Polar Stereographic's (32661 north, 32761 south). The data stays Web Mercator's: it
/// reaches 85.05° of latitude, the poles beyond left blank
#[api(union)]
pub enum PolarProjection {
    /// NSIDC's sea ice polar stereographic, north
    #[api(ts = "'EPSG:3413'")]
    NsidcNorth,
    /// The Arctic's polar stereographic
    #[api(ts = "'EPSG:3995'")]
    Arctic,
    /// The Antarctic's polar stereographic
    #[api(ts = "'EPSG:3031'")]
    Antarctic,
    /// The Universal Polar Stereographic, north
    #[api(ts = "'EPSG:32661'")]
    UpsNorth,
    /// The Universal Polar Stereographic, south
    #[api(ts = "'EPSG:32761'")]
    UpsSouth,
}

/// 'globe': a sphere at low zoom, blending into Web Mercator between zooms 5 and 7, up to three levels later under a
/// tilted camera (it sees much farther than its center: the horizon stays curved). A `ConicProjection`
/// (`'EPSG:2154'`, Lambert-93), a `TransverseProjection` (`'EPSG:5490'`, the Antilles' UTM 20 N) or a `PolarProjection`
/// (`'EPSG:3413'`, the Arctic): a flat view in it,
/// as iTowns' `PlanarView`, its north the grid's, a zoom level the metres per pixel of Web Mercator's at the
/// projection's latitude of origin (46.5° for Lambert-93, the equator for a UTM zone, a polar grid's standard parallel)
/// wherever the view goes; the data
/// placed in it point by point
#[api(union, rename_all = "lowercase")]
pub enum Projection {
    /// A sphere at low zoom, blending into Web Mercator
    Globe,
    /// Web Mercator, flat
    Mercator,
    /// A conic conformal projection of France
    Conic(ConicProjection),
    /// A transverse Mercator projection
    Transverse(TransverseProjection),
    /// A polar stereographic projection
    Polar(PolarProjection),
}

/// The body the map is drawn on: 'earth' (WGS 84, the default), 'moon' (a sphere of 1 737 400 m, no atmosphere),
/// 'mars' (a sphere of 3 396 190 m, its equatorial radius, a thin dusty halo; planetocentric latitudes) or another
/// one. Zoom levels keep their meaning on screen (the Web Mercator tile pyramid), their metres follow the body:
/// altitudes, relief, buildings, 3D Tiles. Off the Earth, the map has none of the Earth's defaults: no basemap, no
/// credits, and space for its background; the Moon and Mars have NASA's relief for `terrain: true`.
#[api(union, rename_all = "lowercase")]
pub enum CelestialBody {
    /// WGS 84
    Earth,
    /// A sphere of 1 737 400 m, no atmosphere
    Moon,
    /// A sphere of 3 396 190 m, a thin dusty halo
    Mars,
    /// Another body, by its radius
    Other(BodyOptions),
}

/// The options of `GeoMap.create`: the camera, the settings (each one's setter changes it afterwards) and what is set
/// at creation only
#[api(
    interface,
    types = "map/layer-spec.ts: DescribedLayer; map/described-controls.ts: ControlSpec; map/attribution-control.ts: AttributionOptions"
)]
pub struct GeoMapOptions {
    /// The camera the map starts with, what it leaves out the default's
    #[api(flatten, ts = "Partial<Camera>")]
    pub camera: Camera,
    /// The settings, each one changed afterwards by its setter
    #[api(flatten, ts = "GeoMapSettings")]
    pub settings: MapSettings,
    /// The body the map is drawn on (default 'earth'); set at creation
    pub body: Option<CelestialBody>,
    /// The basemap (default 'osm-positron'; 'none' off the Earth)
    #[api(attribute)]
    pub basemap: Option<Basemap>,
    /// Opacity of the IGN hillshade over the basemap (France, Géoplateforme), 0 for none (default 0)
    #[api(attribute)]
    pub hillshade: Option<f64>,
    /// What the map draws less of on a device that cannot keep up (`setQuality`): `'high'` (the default) all of it;
    /// `'medium'` at most 1.5 device pixels a CSS pixel, the 3D Tiles coarser far away; `'low'` one device pixel a CSS
    /// pixel, no sun's shadows, the 3D Tiles coarser still; `'auto'` high, less while the frames of a move are slow (a
    /// weak device, a GPU busy with another application): its pixels first, the still map sharp again, then the levels
    /// (`'quality'` event); more again once they are fast
    #[api(attribute, ts = "Quality | 'auto'")]
    pub quality: Option<Page>,
    /// The frames a second the map draws at most, as Cesium's (`setTargetFrameRate`); none by default: the display's rate. A map that keeps
    /// moving (models along their paths, a flow, the clock playing) at 30 does half the GPU's work of 60, for a laptop on
    /// battery or a phone that heats; the clock, flows and models' clips step in the frames drawn only. Drawn on the
    /// display's refreshes that fall on its beat: on a 60 Hz display, 45 draws every other refresh at times
    #[api(attribute)]
    pub target_frame_rate: Option<f64>,
    /// The GPU memory, megabytes, the layers' tiles (3D Tiles, point clouds, vector tiles) and the rasters' tiles may
    /// hold all together: past it the tiles drawn least recently are unloaded, whichever their layer, the vector tiles
    /// (those of the view) kept (`GeoMap.memory`). `'auto'` (the default): 256 on a touch screen (a phone, a tablet: iOS
    /// closes a page past about a gigabyte, the page's workers included), 1024 elsewhere. Set at creation
    #[api(ts = "number | 'auto'")]
    pub memory: Option<Page>,
    /// Multisampled antialiasing of the canvas (default true): the edges of the buildings, 3D Tiles and models smooth.
    /// False draws each pixel once (lines and halos antialias themselves): wide translucent layers, a network's halo over
    /// a region, cost up to four times less on an integrated GPU (MapLibre's default). Set at creation
    pub antialias: Option<bool>,
    /// Mouse, touch and keyboard controls (default true): false for none, whatever `gestures` says
    pub interactive: Option<bool>,
    /// Which gestures move the camera and how fast (`Gestures`; default all, at their speeds); `setGestures` changes
    /// them
    pub gestures: Option<Gestures>,
    /// Accessible name of the map, read by screen readers (default 'Map')
    pub aria_label: Option<String>,
    /// A preset of map options (`IGN_PRESETS`: `'ign'`, `'ign-3d'`, `'ign-ortho-3d'`), the other options over it
    #[api(attribute, ts = "'ign' | 'ign-3d' | 'ign-ortho-3d'")]
    pub preset: Option<Page>,
    /// The folder isard's files are served from: every `isard_*_bg.wasm` of the package's `dist`, and its worker,
    /// `decoder.worker.js`. One option for a bundler that moves them, the `…Url` options below for each one. `isard/vite` sets it for the whole page; default next to the module
    #[api(ts = "string | URL")]
    pub assets_url: Option<Page>,
    /// Where to load the engine on WebGPU from (`isard_webgpu_bg.wasm`), when a bundler does not resolve the default URL
    #[api(ts = "string | URL")]
    pub webgpu_wasm_url: Option<Page>,
    /// Where the decoding workers load the point cloud module from (`isard_points_bg.wasm`, the LAZ decoder of COPC),
    /// when a bundler does not resolve the default URL. Loaded with the first point cloud only
    #[api(ts = "string | URL")]
    pub points_wasm_url: Option<Page>,
    /// Where the decoding workers (or the page, without workers) load the 3D Tiles module from (`isard_tiles3d_bg.wasm`: a
    /// tile's content or a model's file decoded for the GPU), when a bundler does not resolve the default URL. Loaded with
    /// the first tile or model
    #[api(ts = "string | URL")]
    pub tiles3d_wasm_url: Option<Page>,
    /// Where the workers load the vector tiles module from (`isard_vector_tiles_bg.wasm`: the vector tiles read, and
    /// those drawn as geometry, `vectorTiles().vectors()`, made ready for the GPU off the main thread), when a bundler
    /// does not resolve the default URL. Loaded with the first vector tile; without it, no vector tile is read. The archives
    /// module (`isard_archives_bg.wasm`: the tiles of `pmtiles://` and `mbtiles://` files) and the NITF module
    /// (`isard_nitf_bg.wasm`: a NITF file's images) are loaded from beside it
    #[api(ts = "string | URL")]
    pub vector_tiles_wasm_url: Option<Page>,
    /// Where the workers load the grid module from (`isard_grid_bg.wasm`: GRIB2 and NetCDF files read by
    /// `map.readGrids`), when a bundler does not resolve the default URL. Loaded with the first file
    #[api(ts = "string | URL")]
    pub grid_wasm_url: Option<Page>,
    /// Glyphs of the symbol layers: a URL with `{fontstack}` and `{range}` (MapLibre's glyph format; default
    /// OpenFreeMap's fonts, Noto Sans). A vector basemap's labels take the glyphs of its style
    pub glyphs: Option<String>,
    /// Workers decoding 3D Tiles and the model layers' files off the main thread: a count, or false to decode on the main
    /// thread (default: cores - 1, 1 to 4; without workers a model's file is decoded by the same jobs in the page, loaded
    /// with the first model). False (or 0) also decodes the PNG relief and reprojects the equirectangular rasters on the
    /// main thread, else done by the vector tiles' workers. Vector tiles are read by a worker whatever is given here: a
    /// page whose security policy forbids workers shows none
    #[api(ts = "number | false")]
    pub workers: Option<Page>,
    /// Where to load the decoding worker from, when a bundler does not resolve the default URL
    #[api(ts = "string | URL")]
    pub worker_url: Option<Page>,
    /// Credits at the bottom right: false for none, or its options (default true: the credits of the basemap,
    /// hillshade and relief in use, compact on maps narrower than 640 px)
    #[api(ts = "boolean | AttributionOptions")]
    pub attribution_control: Option<Page>,
    /// The layers added once the map is made, in this order, each by its type and the options of its `add…` method as
    /// `map.load` takes it (`{ type: 'raster', url }`, `{ type: 'lines', data, color }`, `{ type: 'pmtiles', url }`…):
    /// the map's description in one object. A feature layer's `data` may be the URL of a GeoJSON file, downloaded first.
    /// `create` resolves with them added, one that cannot be left out and told by the `error` event; each layer's
    /// `ready`, once it is drawn. An `id` keeps a layer across
    /// `map.setSpec`
    #[api(ts = "readonly DescribedLayer[]")]
    pub layers: Option<Page>,
    /// The controls put in the map's corners once it is made, each by its type and the options of its class:
    /// `{ type: 'navigation', position: 'top-right', visualizePitch: true }`, `'scale'`, `'search'`, `'coordinates'`,
    /// `'minimap'`, `'time'`, `'attribution'` (one listed takes the place of `attributionControl`'s)
    #[api(ts = "readonly ControlSpec[]")]
    pub controls: Option<Page>,
}

/// Where the pointer is on the map
#[api(interface)]
pub struct MapPointerEvent {
    /// On the canvas, CSS pixels
    pub point: Point,
    /// Undefined above the horizon
    #[api(required, ts = "LonLat | undefined")]
    pub lon_lat: Option<LonLat>,
}

/// What 'hoverfeature' found under the pointer
#[api(interface)]
pub struct MapHoverFeatureEvent {
    /// Where the pointer is
    #[api(flatten)]
    pub pointer: MapPointerEvent,
    /// The feature under the pointer (see `GeoMap.pickFeature`), undefined if none
    #[api(required, ts = "FeatureHit | undefined")]
    pub hit: Option<FeatureHit>,
}

/// What 'error' tells: something the map could not load
#[api(interface)]
pub struct MapErrorEvent {
    /// The failure. The secrets of its URLs are left out: a password, the values of the query's parameters but those of
    /// the OGC services and of the tiles
    #[api(ts = "Error")]
    pub error: Page,
    /// Its message
    pub message: String,
    /// The layer it concerns, when it is on the map
    #[api(required, ts = "Layer | undefined")]
    pub layer: Option<Page>,
    /// For a layer of `create`'s `layers` left out: its `id` in the description, else its place (`'layers[2]'`)
    #[api(required, ts = "string | undefined")]
    pub id: Option<String>,
    /// `'terrain'` for the relief
    #[api(required, ts = "'terrain' | undefined")]
    pub source: Option<String>,
    /// The URL as it was given (a tile template, a tileset), its secrets left out
    #[api(required, ts = "string | undefined")]
    pub url: Option<String>,
}

/// The map's events (`map.on`): its size, its pointer, its frames, its quality, its GPU; its camera's and its time's
/// are declared with them (`navigation::api::CameraEvents`, `TimeEvents`)
#[api(events, host = "GeoMap", name = "MapEvents")]
pub enum MapEvents {
    /// The map changed size (CSS pixels)
    #[api(ts = "{ width: number; height: number }")]
    Resize(Page),
    /// The pointer moved over the map (at most once per frame, not while dragging)
    Hover(MapPointerEvent),
    /// What is under the pointer, picked without stalling the GPU: a frame or two after 'hover', only while listened to
    /// (radius and layers in `GeoMap.hoverPicking`)
    Hoverfeature(MapHoverFeatureEvent),
    /// Click without drag
    Click(MapPointerEvent),
    /// A frame was drawn; duration of the engine call in milliseconds
    #[api(ts = "{ ms: number }")]
    Render(Page),
    /// The map's quality changed, by `setQuality`, or a level down or up by `'auto'`
    #[api(ts = "{ quality: Quality }")]
    Quality(Page),
    /// The WebGPU device was lost (a phone taking its memory back, the GPU process gone) and the map made again at
    /// once, lighter: the low quality, and the GPU memory budget halved at each loss. Once per loss, when the new device
    /// is there or refused: `restored` false when the browser gave none, the map then blank for good (the error
    /// reported, its `cause` the browser's). `losses`: how many so far
    #[api(ts = "{ reason: string; message: string; losses: number; restored: boolean }")]
    Gpulost(Page),
    /// Everything in view is loaded and drawn, nothing moves: the end of a load, once after each change (as MapLibre's
    /// `idle`). Tiles requested by the first frame count, so it never fires before they arrive.
    #[api(ts = "Record<string, never>")]
    Idle(Page),
    /// The pointer left the canvas (a mouse going out of the map, or onto a control or marker)
    #[api(ts = "Record<string, never>")]
    Leave(Page),
    /// Something could not be loaded (a layer's tiles or file, the relief, a layer of `create`'s `layers`): once for a
    /// server that is down, not at each tile nor retry. Without a listener, the console says it, as MapLibre's
    Error(MapErrorEvent),
    /// The clipping volume moved or was sized by its handles (`ClipVolume.handles`): the volume now set
    Clipvolume(ClipVolume),
}

/// `GeoMap`'s layers compared
#[api(class, map_methods)]
impl CompareMethods {
    /// Compares two states of a place: `layers` shown on one side of a vertical line only, at `position` CSS pixels from
    /// the left of the map (left of it by default, `side: 'right'` for the other), the layers beneath them on the other
    /// side; `other`: layers shown on the other side only (two meshes of a place, each on its side). Set again as the
    /// line moves (a slider, a drag); undefined stops
    #[api(
        engine = "setSwipe",
        kept = "swipe",
        args = "swipeValues",
        from = "map/swipe.ts",
        python = false
    )]
    fn set_swipe(#[api(ts = "SwipeOptions | undefined")] options: SwipeOptions) {}
}

/// Layers shown on one side of a vertical line only (`GeoMap.setSwipe`)
#[api(interface, types = "layers/layers.ts: Layer")]
pub struct SwipeOptions {
    /// CSS pixels from the left of the map
    pub position: f64,
    #[api(ts = "readonly Layer[]")]
    pub layers: Page,
    /// The side they show on (default 'left')
    #[api(ts = "'left' | 'right'")]
    pub side: Option<Side>,
    /// Layers shown on the other side only: two meshes of the same place, each on its side, never drawn over each other
    #[api(ts = "readonly Layer[]")]
    pub other: Option<Page>,
}

/// An effect over the frame, in WGSL (`EffectOptions`): drawn over the whole frame once it is drawn, labels and overlays'
/// images included, the effects one after the other in their `order`. An outline from the scene's depth, a color
/// grading, a fog. One that does not compile is reported in the console and left out. An effect that moves with the time
/// (`fx.size.z`) asks for its frames (`requestRender`)
#[api(
    class,
    scene_object,
    method = "addEffect",
    options = "EffectOptions",
    engine_add = "addEffect",
    engine_remove = "removeEffect",
    file = "map/effect.ts",
    converters = "map/effect.ts",
    component = "Effect"
)]
impl Effect {
    /// The numbers its WGSL reads (`fx.values`), 48 at most
    #[api(setting = "values", convert = "sendEffectValues", default = "[]")]
    fn set_values(#[api(ts = "ArrayLike<number>")] values: Page) {}

    /// Whether it is drawn
    #[api(setting = "enabled", engine = "setEffectEnabled", default = "true")]
    fn set_enabled(enabled: bool) {}
}

/// An effect over the frame, in WGSL. It defines `fn effect(p: vec2<f32>, uv: vec2<f32>) -> vec4<f32>`: the color of
/// device pixel `p` (`uv` from 0 to 1 over the canvas, rows down), with these before it:
///
/// - `color_at(p: vec2<i32>)`, `color(uv: vec2<f32>)` (filtered): the frame so far, the map's or the effect before's;
/// - `depth_at(p)`: the scene's depth, 0 near to 1 far (1 where nothing solid stands, or without `depth`);
/// - `position_at(p)`: where the scene stands, metres from the view's center (x east, y south, z up), and
///   `distance_at(p)`: metres from the eye;
/// - `layer_at(p)`, `feature_at(p)`: the layer drawn there (its `id`, 0 for none) and its feature's index (a hit's
///   `index`, `0xffffffff` for none), with `ids`;
/// - `fx.values`: the page's numbers (`array<vec4<f32>, 12>`), `fx.size`: the canvas in device pixels, the time in
///   seconds, the pixel ratio; `view`: the frame's view (`view.wgsl`).
#[api(options)]
pub struct EffectOptions {
    #[api(required)]
    pub wgsl: String,
    /// Its numbers (`fx.values`), 48 at most
    #[api(ts = "ArrayLike<number>")]
    pub values: Option<Page>,
    /// Reads the scene's depth (`depth_at`, `position_at`): the relief and the solid layers (default false)
    #[api(default = "false")]
    pub depth: Option<bool>,
    /// Reads the features' ids (`layer_at`, `feature_at`): the pickable layers drawn once more each frame, as the
    /// picking draws them, a fill layer's fills on flat ground among them; not the fills and lines drawn into the
    /// ground's pages (a vector layer's, a fill or line layer's over the relief), nor the map's basemap (default false)
    #[api(default = "false")]
    pub ids: Option<bool>,
    /// Its place among the effects, the lower first (default 0; the same, in the order added)
    #[api(default = "0")]
    pub order: Option<f64>,
    /// Whether it is drawn (default true)
    pub enabled: Option<bool>,
}

/// Where a new layer goes: under `before`, or on top of the others (under the labels kept on top)
#[api(interface, types = "layers/layers.ts: Layer")]
pub struct Placement {
    /// The layer it goes under
    #[api(ts = "Layer")]
    pub before: Option<Page>,
}

/// What a pick looks at: within `radius` CSS pixels of the point (default 0), among `layers` (default every layer;
/// the others hide nothing)
#[api(interface, types = "layers/layers.ts: Layer")]
pub struct PickOptions {
    /// CSS pixels around the point
    pub radius: Option<f64>,
    /// The layers looked at
    #[api(ts = "readonly Layer[]")]
    pub layers: Option<Page>,
}

/// A picked feature: its layer handle, its index there (in its tile or node, `node`, for vector tiles and point
/// clouds) and, for line, circle, fill, extrusion, point cloud and 3D
/// Tiles layers, the feature itself (a building of 3D Tiles with its properties); for a custom layer that picks, what
/// its `pick` answers there (`isard/three`: three's nearest `Intersection`)
#[api(interface, types = "layers/layers.ts: Layer")]
pub struct FeatureHit {
    /// Its layer
    #[api(ts = "Layer")]
    pub layer: Page,
    /// Its index in the layer, or in its tile or node
    pub index: f64,
    /// Its tile or node, for vector tiles and point clouds
    pub node: Option<f64>,
    /// The feature itself, where the layer has it
    #[api(ts = "Feature | undefined")]
    pub feature: Page,
    /// What a custom layer's `pick` answers there
    #[api(ts = "unknown")]
    pub object: Option<Page>,
}

/// The GPU memory of a map's layers (`GeoMap.memory`), bytes
#[api(interface, types = "layers/layers.ts: Layer")]
pub struct MapMemory {
    /// What they may hold (`GeoMapOptions.memory`)
    pub budget: f64,
    /// What they hold: the tiles of the 3D Tiles, point clouds and vector tiles, the pools of the rasters' tiles (the
    /// relief's included), each one's full from its creation
    pub held: f64,
    /// Each layer's, bottom first
    #[api(ts = "{ layer: Layer; bytes: number }[]")]
    pub layers: Page,
}

/// The GPU time of a frame (`GeoMap.gpuTimings`), in all and by part (ms)
#[api(interface, types = "layers/layers.ts: Layer")]
pub struct MapGpuTimings {
    /// The frame's number
    pub frame: f64,
    /// The whole frame's
    pub ms: f64,
    /// The backdrop (sky, globe), the ground (the raster layers over the relief), each layer (with its handle), the
    /// shadows, the panorama, the viewshed
    #[api(
        ts = "{ part: 'backdrop' | 'ground' | 'layer' | 'shadows' | 'panorama' | 'viewshed' | 'projectors' | 'effects'; layer?: Layer; ms: number }[]"
    )]
    pub parts: Page,
}

/// How long `GeoMap.report` records: `seconds` (default 5), the map moved meanwhile to measure its frames
#[api(interface)]
pub struct MapReportOptions {
    /// How long it records (default 5)
    pub seconds: Option<f64>,
}

/// A layer as it was at the end of the report: its kind, its mean GPU time a frame (ms, where measured), the GPU
/// memory it holds (bytes) and its counters (its `stats()`, the raster layers' `GeoMap.stats`)
#[api(
    interface,
    types = "layers/layers.ts: Layer; generated/wasm/isard_webgpu.js: NetworkStats, PointCloudStats, RasterLayerStats, Tiles3dStats"
)]
pub struct MapReportLayer {
    /// Its handle
    #[api(ts = "Layer")]
    pub layer: Page,
    /// What it draws, in a word or two (`'3d tiles'`)
    pub kind: String,
    /// Its mean GPU time a frame, milliseconds
    pub gpu_ms: Option<f64>,
    /// The GPU memory it holds
    pub bytes: Option<f64>,
    /// Its counters
    #[api(ts = "RasterLayerStats | Tiles3dStats | PointCloudStats | NetworkStats")]
    pub stats: Option<Page>,
}

/// A cause of slowness the report found (`isard_map::report`): what it is, how bad, what to do about it, and its layer
/// if it has one
#[api(interface, types = "layers/layers.ts: Layer")]
pub struct MapReportCause {
    /// What it is
    #[api(
        ts = "'slow-frames' | 'gpu-bound' | 'cpu-bound' | 'gpu-layer' | 'long-tasks' | 'still-frames' | 'slow-server' | 'wms' | 'failed-requests' | 'heavy-requests' | 'many-tiles' | 'rasters-waiting' | 'memory-full'"
    )]
    pub code: String,
    /// How bad it is
    #[api(ts = "'high' | 'medium' | 'low'")]
    pub severity: String,
    /// It in a sentence, with its numbers
    pub message: String,
    /// What to do about it
    pub remedy: String,
    /// The layer it comes from
    #[api(ts = "Layer")]
    pub layer: Option<Page>,
}

/// Where a map spent its time while `GeoMap.report` recorded: its frames (their intervals while drawn one after the
/// other, the engine's time on the main thread, those drawn while nothing changed), its GPU time by part (WebGPU with
/// `timestamp-query`, the last third of the recording), the main thread's long tasks (Chromium), the requests of the
/// page and its workers by server, its layers, its GPU memory, and the causes found with what to do. `JSON.stringify`
/// gives it whole, its layers by id and kind, for an issue.
#[api(interface)]
pub struct MapReport {
    /// How long it recorded
    pub seconds: f64,
    /// Its frames
    pub frames: MapReportFrames,
    /// The parts' mean a frame: on a GPU drawing by tiles (Apple's), more than the frame
    #[api(ts = "{ frames: number; ms: number; parts: MapGpuTimings['parts'] }")]
    pub gpu: Option<Page>,
    /// The main thread's tasks over 50 ms
    #[api(ts = "{ count: number; ms: number; worst: number }")]
    pub long_tasks: Option<Page>,
    /// The requests, the servers the most asked first
    #[api(ts = "{ count: number; bytes: number; failed: number; hosts: MapReportHost[] }")]
    pub requests: Page,
    /// Its layers at the end
    #[api(required)]
    pub layers: Vec<MapReportLayer>,
    /// The GPU memory its layers may hold, and hold
    #[api(ts = "{ budget: number; held: number }")]
    pub memory: Page,
    /// What holds the map back, in a word and a sentence with its numbers
    pub limit: MapReportLimit,
    /// What slows it down, the most severe first
    #[api(required)]
    pub causes: Vec<MapReportCause>,
    /// It whole, its layers by id and kind: what `JSON.stringify` takes
    #[api(name = "toJSON", ts = "() => unknown")]
    pub to_json: Page,
}
