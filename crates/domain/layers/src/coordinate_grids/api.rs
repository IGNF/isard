//! The coordinate grids of the public API (`map.addCrsGrid`, `map.addMgrsGrid`), declared once for every binding: the
//! map's methods, their options, what their labels say. Never compiled: wasm-facade reads it (`wasm-facade.toml`).
//! The grids themselves (`CrsGrid`, `MgrsGrid`) are the page's (`cartography/coordinate-grids.ts`): layers made again as
//! the camera stops.

/// The coordinate grids drawn over the map
#[api(class, map_methods)]
impl CoordinateGridMethods {
    /// The grid of a projected CRS over the map (see `CrsGridOptions`): Lambert-93's kilometric grid by default, its lines
    /// every round step fitted to the zoom, labelled with their coordinate along the view's west and south edges, made
    /// again as the camera stops, kept to the CRS's area of use (`extent`), that area's rectangle shaded under them on
    /// request (`footprint`). `grid.remove()` takes it away
    #[api(
        function = "addCrsGrid",
        from = "cartography/coordinate-grids.ts",
        returns = "CrsGrid",
        python = false
    )]
    fn add_crs_grid(#[api(default = "{}")] options: CrsGridOptions) {}

    /// The MGRS grid (#263): the UTM zones and latitude bands far out, then the 100 km squares named, then their 10 km
    /// and 1 km lines labelled with their kilometres; made again as the camera stops
    #[api(
        function = "addMgrsGrid",
        from = "cartography/coordinate-grids.ts",
        returns = "MgrsGrid",
        python = false
    )]
    fn add_mgrs_grid(#[api(default = "{}")] options: MgrsGridOptions) {}

    /// The bearing (degrees) at which a projected CRS's grid north points up at a position (default the view's
    /// center): `map.easeTo({ bearing: map.gridNorth('EPSG:2154') })` faces Lambert-93's north
    #[api(
        function = "gridNorthOf",
        from = "cartography/coordinate-grids.ts",
        returns = "number",
        python = false
    )]
    fn grid_north(#[api(ts = "CrsLike")] crs: Page, #[api(ts = "LonLat", optional)] lon_lat: Option<LonLat>) {}
}

/// The options of `GeoMap.addMgrsGrid`
#[api(interface)]
pub struct MgrsGridOptions {
    /// Default `'#7a2f2f'`
    pub color: Option<String>,
    /// CSS pixels (default 1)
    pub width: Option<f64>,
    /// 0 to 1 (default 0.8)
    pub opacity: Option<f64>,
    /// The zones', squares' and lines' names (default true)
    pub labels: Option<bool>,
}

/// A label of the MGRS grid: its text, larger for a zone's or a square's name than for a line's kilometres
#[api(interface)]
pub struct MgrsGridLabel {
    /// Its text
    pub text: String,
    /// A zone's or a square's name
    pub name: bool,
}

/// The options of `GeoMap.addCrsGrid`
#[api(interface)]
pub struct CrsGridOptions {
    /// The CRS (default `'EPSG:2154'`, Lambert-93)
    #[api(ts = "CrsLike")]
    pub crs: Option<Page>,
    /// The step between two lines, in the CRS's units (default: fitted to the zoom, some 150 CSS pixels)
    pub spacing: Option<f64>,
    /// Default `'#3b4a6b'`
    pub color: Option<String>,
    /// CSS pixels (default 1)
    pub width: Option<f64>,
    /// 0 to 1 (default 0.7)
    pub opacity: Option<f64>,
    /// The lines' coordinates written along the view's west and south edges (default true)
    pub labels: Option<bool>,
    /// The area the lines stay in, `[west, south, east, north]` in degrees (default: the CRS's area of use, Lambert-93's
    /// for Lambert-93; none for another CRS, the lines then over the whole view)
    #[api(ts = "[west: number, south: number, east: number, north: number]")]
    pub extent: Option<[f64; 4]>,
    /// That area's rectangle in the CRS shaded and edged under the lines, bent as the map draws it: `true`, or its color
    /// (default the grid's) and the shade's opacity (default 0.1). Nothing without an area
    #[api(ts = "boolean | { color?: string; opacity?: number }")]
    pub footprint: Option<Page>,
}

/// A CRS grid label's text and where it stands of its point
#[api(interface)]
pub struct CrsGridLabel {
    /// Its text
    pub text: String,
    /// The corner or the side of it at its point
    #[api(ts = "'bottom-left' | 'left'")]
    pub anchor: String,
}
