//! The flow layer of the public API (`map.addFlow`), declared once for every binding: its options, its settings and
//! the engine's calls behind them, and the map's methods that make its fields (`windFields`, `windAt`). Never compiled:
//! wasm-facade reads it (`wasm-facade.toml`), isard's TypeScript target writes the class from it
//! (`weather/flow.api.ts`). The engine does the rest: the fields read at the layer's time or the map's
//! (`layer::FlowLayer`), the particles stepped in each frame while it plays.

/// Particles carried by a field of velocities (a wind's, a current's east and north components on a grid of longitudes
/// and latitudes, m/s), their trails drawn on the globe and the relief, animated and colored by speed: wind maps,
/// currents. Its fields are a model's hours, the one shown at its time the mix of the two around it
#[api(
    class,
    map_layer,
    method = "addFlow",
    options = "FlowOptions",
    deps = "map: GeoMap",
    engine_add = "addFlow",
    file = "weather/flow.api.ts",
    types = "util/color.ts: Ramp"
)]
impl FlowLayer {
    /// Its fields at their times (a model's hours), or a field alone: on another grid, the trails start again
    #[api(setting = "fields", engine = "setFlowFields")]
    fn set_fields(#[api(ts = "readonly TimedField[] | FlowField")] fields: Page) {}

    /// The time its fields are mixed at: between two of the model's hours, the field goes linearly from one to the
    /// other (before the first and after the last, theirs); the particles go on. Undefined: its first field's
    #[api(setting = "time", engine = "setFlowTime")]
    fn set_time(#[api(ts = "Date | number | undefined")] time: Option<f64>) {}

    /// Its fields mixed at the map's time (`GeoMap.setTime`, `play`), following it, rather than at its own
    #[api(setting = "clock", engine = "setFlowClock", default = "options.clock ?? false")]
    fn set_clock(clock: bool) {}

    /// Its particles move, a step each frame the map draws; false: they stop where they are
    #[api(setting = "playing", engine = "setFlowPlaying", default = "options.playing ?? true")]
    fn set_playing(playing: bool) {}

    /// The look of its trails; a change gives some of it, the rest kept (those never given at their defaults)
    #[api(
        setting = "style",
        engine = "setFlowStyle",
        merge,
        default = "{ colors: options.colors, width: options.width, opacity: options.opacity, height: options.height, speed: options.speed, density: options.density }"
    )]
    fn set_style(#[api(ts = "{ [K in keyof FlowStyle]?: FlowStyle[K] | undefined }")] style: Page) {}

    /// @internal Two fields on one grid (`{ east, north }`: the flows of a wind of 1 m/s towards the east and the
    /// north) mixed by `weights`, in place of its fields at times (a city's streets, `streetWind`)
    #[api(setting = "basis", engine = "setFlowBasis", internal)]
    fn set_basis(#[api(ts = "{ east: FlowField; north: FlowField } | undefined")] basis: Option<Page>) {}

    /// @internal A basis' weights: a wind of `weights[0]` m/s towards the east and `weights[1]` towards the north
    #[api(setting = "weights", engine = "setFlowWeights", internal)]
    fn set_weights(#[api(ts = "[u: number, v: number] | undefined")] weights: Option<Vec<f64>>) {}

    /// Moves the particles by `seconds` at once (a still image after so many steps, paused); whether they moved (none
    /// in view, or no field: the map stays idle)
    #[api(query = "stepFlow", returns = "boolean | undefined")]
    fn step(seconds: f64) {}
}

/// What `map.addFlow` takes: its fields, its time, its particles, the look of their trails
#[api(options)]
pub struct FlowOptions {
    /// Its fields at their times, on one grid (a model's hours: `windFields`), or a field alone
    #[api(required, ts = "readonly TimedField[] | FlowField")]
    pub fields: Page,
    /// The time the fields are mixed at (default the first one's)
    #[api(ts = "Date | number")]
    pub time: Option<f64>,
    /// The fields mixed at the map's time (`GeoMap.setTime`, `play`), following it, rather than at `time`
    pub clock: Option<bool>,
    /// Particles moving, rounded up to a multiple of 4096 (default 16384)
    #[api(option)]
    pub particles: Option<u32>,
    /// Positions of a trail, one each 60th of a second (default 24): longer trails, more to draw
    #[api(option)]
    pub trail: Option<u32>,
    /// Moving from the start (default true); `setPlaying` and `step` after
    pub playing: Option<bool>,
    /// The colors of the speeds (m/s), linear between them, up to 8 (default from calm blue to storm red)
    #[api(ts = "Ramp")]
    pub colors: Option<Page>,
    /// Width of a trail, CSS pixels (default 1.5)
    pub width: Option<f32>,
    /// 0 to 1 (default 0.9)
    pub opacity: Option<f32>,
    /// Metres over the ground (default 0)
    pub height: Option<f32>,
    /// Speed on screen: pixels a second for 10 m/s, whatever the zoom (default 60)
    pub speed: Option<f64>,
    /// Particles moving for each 100 × 100 CSS pixels of the view, the screen as dense at any zoom (default 60; at most
    /// `particles`)
    pub density: Option<f64>,
}

/// The fields of a flow layer made from a model's grids (`readGrids`)
#[api(class, map_methods)]
impl FieldsMethods {
    /// The grids of a GRIB2 or classic NetCDF file (its URL, or its bytes): a weather or ocean model's fields on grids
    /// of longitudes and latitudes, read on a decoding worker by the grid module (loaded with the first file). GRIB2 on
    /// a regular latitude/longitude grid, packed simply, in groups or in groups of spatial differences (NOAA's GFS);
    /// NetCDF-3 with the CF conventions. `windFields` pairs a wind's components into the fields of `addFlow`;
    /// `options.signal` aborts the reading
    #[api(engine = "readGrids", returns = "Promise<Grid[]>")]
    fn read_grids(
        #[api(ts = "string | URL | ArrayBuffer | Uint8Array")] source: Page,
        #[api(ts = "{ signal?: AbortSignal }", optional)] options: Option<Page>,
    ) {
    }

    /// The fields of a flow layer from grids: their east and north components (by their standard names
    /// `eastward_wind`… or names `UGRD`, `u10`…; `which` names them) paired by time and level, at a level (by default
    /// the first found: a model's 10 m wind), sorted by time
    #[api(engine = "windFields", returns = "TimedField[]")]
    fn wind_fields(
        #[api(ts = "readonly Grid[]")] grids: Page,
        #[api(ts = "WindComponents", optional)] which: Option<Page>,
    ) {
    }

    /// The wind at a place and a time (east and north, m/s) from a model's fields (`windFields`): between two of its
    /// hours, the mix of the two; undefined outside the fields or where they have none. The wind far away of a city's
    /// streets (`vectorTiles().streetWind`), as a clock runs
    #[api(engine = "windAt", returns = "[u: number, v: number] | undefined")]
    fn wind_at(
        #[api(ts = "readonly TimedField[]")] fields: Page,
        #[api(ts = "Date | number")] time: Page,
        #[api(ts = "LonLat")] lon_lat: Page,
    ) {
    }
}
