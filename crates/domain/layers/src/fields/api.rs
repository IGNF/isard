//! The flow layer of the public API (`map.addFlow`), declared once for every binding: its options, its settings and
//! the engine's calls behind them, and the map's methods that make its fields (`windFields`, `windAt`). Never compiled:
//! wasm-facade reads it (`wasm-facade.toml`), isard's TypeScript target writes the class from it
//! (`generated/weather/flow.ts`). The engine does the rest: the fields read at the layer's time or the map's
//! (`layer::FlowLayer`), the particles stepped in each frame while it plays. The street wind layer
//! (`map.addStreetWind`, `generated/weather/street-wind.ts`) is a flow layer whose square of streets follows the view
//! (`street_wind::StreetWindLayer`).

/// Particles carried by a field of velocities (a wind's, a current's east and north components on a grid of longitudes
/// and latitudes, m/s), their trails drawn on the globe and the relief, animated and colored by speed: wind maps,
/// currents. Its fields are a model's hours, the one shown at its time the mix of the two around it
#[api(
    class,
    map_layer,
    method = "addFlow",
    description = "flow",
    options = "FlowOptions",
    deps = "map: GeoMap",
    engine_add = "addFlow",
    file = "weather/flow.ts",
    types = "util/color.ts: Ramp"
)]
impl FlowLayer {
    /// Shows the layer or hides it: hidden, it is not drawn, not picked and asks for no new tile; what it holds is kept
    #[api(setting = "visible", engine = "setLayerVisible", default = "options.visible ?? true")]
    fn set_visible(visible: bool) {}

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
    /// north) mixed by `weights`, in place of its fields at times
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
    /// Shown (default true); `setVisible` after
    pub visible: Option<bool>,
}

/// The wind through a city's streets around the view, as particles at street level between the buildings of a vector
/// basemap: the air goes round the blocks and faster through the narrow streets (a potential flow round the buildings'
/// footprints, without wake). The square of streets around the view is solved on a decoding worker from street level
/// (`minZoom`) and again once the view leaves its middle; a new wind far away (`setWind`) turns the flow at once,
/// nothing solved again. `ready` resolves once the first square is shown
#[api(
    class,
    map_layer,
    method = "addStreetWind",
    description = "streetWind",
    component = "StreetWind",
    options = "StreetWindOptions",
    deps = "map: GeoMap",
    engine_add = "addStreetWind",
    file = "weather/street-wind.ts",
    types = "util/color.ts: Ramp"
)]
impl StreetWindLayer {
    /// Shows the layer or hides it: hidden, it is not drawn, not picked and asks for no new tile; what it holds is kept
    #[api(setting = "visible", engine = "setLayerVisible", default = "options.visible ?? true")]
    fn set_visible(visible: bool) {}

    /// The wind far away, `[u, v]`: m/s towards the east and towards the north
    #[api(setting = "wind", engine = "setStreetWind", default = "options.wind ?? [3, 2]")]
    fn set_wind(#[api(ts = "[u: number, v: number]")] wind: Vec<f64>) {}

    /// @internal Where it reads its buildings and how finely it solves them (its options)
    #[api(
        setting = "streets",
        engine = "setStreetWindStreets",
        internal,
        default = "{ style: options.styleUrl, layers: options.layers, size: options.size, cell: options.cell, iterations: options.iterations, minZoom: options.minZoom }"
    )]
    fn set_streets(
        #[api(
            ts = "{ style: string; layers?: readonly string[] | undefined; size?: number | undefined; cell?: number | undefined; iterations?: number | undefined; minZoom?: number | undefined }"
        )]
        streets: Page,
    ) {
    }

    /// Its particles move, a step each frame the map draws; false: they stop where they are
    #[api(setting = "playing", engine = "setFlowPlaying", default = "options.playing ?? true")]
    fn set_playing(playing: bool) {}

    /// The look of its trails; a change gives some of it, the rest kept (those never given at their defaults)
    #[api(
        setting = "style",
        engine = "setFlowStyle",
        merge,
        default = "{ colors: options.colors, width: options.width, opacity: options.opacity, height: options.height ?? 3, speed: options.speed, density: options.density }"
    )]
    fn set_style(#[api(ts = "{ [K in keyof FlowStyle]?: FlowStyle[K] | undefined }")] style: Page) {}

    /// Moves the particles by `seconds` at once (a still image after so many steps, paused); whether they moved (none
    /// in view, or no square solved yet: the map stays idle)
    #[api(query = "stepFlow", returns = "boolean | undefined")]
    fn step(seconds: f64) {}
}

/// What `map.addStreetWind` takes: the basemap whose buildings it goes round, its square, the wind, the look of its
/// trails
#[api(options)]
pub struct StreetWindOptions {
    /// The URL of the basemap's MapLibre style (`OPENFREEMAP_STYLES.liberty`): its first vector source holds the
    /// buildings, read at its deepest level
    #[api(required)]
    pub style_url: String,
    /// The tiles' layers holding the buildings (default `['building', 'bati_surf']`: OpenMapTiles', the IGN's)
    #[api(ts = "readonly string[]")]
    pub layers: Option<Vec<String>>,
    /// The wind far away, `[u, v]`: m/s towards the east and towards the north (default `[3, 2]`)
    #[api(ts = "[u: number, v: number]")]
    pub wind: Option<Vec<f64>>,
    /// Side of the square solved around the view, metres (default 1200)
    pub size: Option<f64>,
    /// Side of a cell of its grid, metres (default 4): smaller, the narrow streets better seen, longer to solve
    pub cell: Option<f64>,
    /// The solver's sweeps (default 300)
    pub iterations: Option<u32>,
    /// No wind below this zoom (default 15, street level)
    pub min_zoom: Option<f64>,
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
    /// Metres over the ground (default 3)
    pub height: Option<f32>,
    /// Speed on screen: pixels a second for 10 m/s, whatever the zoom (default 60)
    pub speed: Option<f64>,
    /// Particles moving for each 100 × 100 CSS pixels of the view, the screen as dense at any zoom (default 60; at most
    /// `particles`)
    pub density: Option<f64>,
    /// Shown (default true); `setVisible` after
    pub visible: Option<bool>,
}

/// The fields of a flow layer made from a model's grids (`readGrids`)
#[api(class, map_methods)]
impl FieldsMethods {
    /// The grids of a GRIB2 or classic NetCDF file (its URL, or its bytes): a weather or ocean model's fields on grids
    /// of longitudes and latitudes, read on a decoding worker by the grid module (loaded with the first file). GRIB2 on
    /// a regular latitude/longitude grid, packed simply, in groups, in groups of spatial differences (NOAA's GFS) or
    /// with CCSDS (Météo-France's AROME, ECMWF's open data);
    /// NetCDF-3 with the CF conventions. `windFields` pairs a wind's components into the fields of `addFlow`;
    /// `options.signal` aborts the reading
    #[api(engine = "readGrids", returns = "Promise<Grid[]>")]
    fn read_grids(
        #[api(ts = "string | URL | ArrayBuffer | Uint8Array")] source: Page,
        #[api(ts = "{ signal?: AbortSignal }", optional)] options: Option<Page>,
    ) {
    }

    /// The fields of a flow layer from grids: their east and north components (by their standard names
    /// `eastward_wind`… or names `UGRD`, `u10`…; `which` names them) paired by time, level, ensemble member and place,
    /// sorted by time. One component at one level, of one member and over one region: those of the first found that
    /// `which` allows (a model's 10 m wind). Throws when an east component has several north ones, none with its name
    #[api(engine = "windFields", returns = "TimedField[]")]
    fn wind_fields(
        #[api(ts = "readonly Grid[]")] grids: Page,
        #[api(ts = "WindComponents", optional)] which: Option<Page>,
    ) {
    }

    /// The wind at a place and a time (east and north, m/s) from a model's fields (`windFields`): between two of its
    /// hours, the mix of the two; undefined outside the fields or where they have none. The wind far away of a city's
    /// streets (`StreetWindLayer.setWind`), as a clock runs
    #[api(engine = "windAt", returns = "[u: number, v: number] | undefined")]
    fn wind_at(
        #[api(ts = "readonly TimedField[]")] fields: Page,
        #[api(ts = "Date | number")] time: Page,
        #[api(ts = "LonLat")] lon_lat: Page,
    ) {
    }

    /// The fields of an image (PNG, as wind maps ship them), a flow layer's `fields`: the east component in red, the north
    /// in green, each scaled from 0-255 to its range (`u`, `v`, m/s), none where the image is less than half opaque,
    /// its pixels the grid's points over `bounds`; `count` fields one under the other (a model's hours, the first at
    /// the top; default 1)
    #[api(
        function = "flowFieldsFromImage",
        from = "weather/image-fields.ts",
        returns = "Promise<FlowField[]>",
        python = false
    )]
    fn flow_fields_from_image(
        #[api(ts = "string | URL")] url: Page,
        #[api(ts = "ImageFields")] fields: Page,
        #[api(ts = "RequestInit", optional)] init: Option<Page>,
    ) {
    }
}
