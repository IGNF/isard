//! The raster layer of the public API (`map.addRaster`), declared once for every binding: its options, its settings and
//! the engine's calls behind them. Never compiled: wasm-facade reads it (`wasm-facade.toml`), isard's TypeScript target
//! writes the class from it (`cartography/raster.api.ts`) over its hand-written base (`cartography/raster.ts`: where its
//! tiles come from, the map's time it follows, its mask's tiles), which also holds its converters.

/// Raster tiles (basemaps, overlays): Web Mercator tiles of a URL, or reprojected from another `grid` (longitudes and
/// latitudes, Lambert-93, UTM…), a Cloud-Optimized GeoTIFF, a PMTiles archive or an MBTiles file, or tiles the
/// application draws (`loader`)
#[api(
    class,
    map_layer,
    method = "addRaster",
    options = "RasterOptions",
    deps = "map: GeoMap",
    engine_add = "addRaster",
    base = "RasterLayerBase",
    values = "engineValues",
    credits = "attribution",
    file = "cartography/raster.api.ts",
    converters = "./raster.ts",
    types = "types.ts: RasterGrid, RasterMask; util/color.ts: Ramp; geodesy/geodesy.api.ts: CrsLike"
)]
impl RasterLayer {
    /// Its opacity and saturation; a change gives one or both, the other kept
    #[api(
        setting = "style",
        convert = "sendStyle",
        merge,
        default = "{ opacity: options.opacity ?? 1, saturation: options.saturation ?? 1 }"
    )]
    fn set_style(style: RasterStyle) {}

    /// Where it shows: within a mask, or outside it (undefined: everywhere); a change loads its tiles again
    #[api(setting = "mask", convert = "sendMask", companion = "maskChanged")]
    fn set_mask(#[api(ts = "RasterMask | undefined")] mask: Option<Page>) {}
}

/// What `map.addRaster` takes: where its tiles come from, how they are drawn
#[api(options)]
pub struct RasterOptions {
    /// Tile URL with {z}, {x} and {y} (256 px tiles), `{bbox}` (a WMS `GetMap` in EPSG:3857) or `{time}` (`time`), a
    /// Cloud-Optimized GeoTIFF (`.tif`, `.tiff`: its overviews chosen by the view, its tiles read by range requests and
    /// reprojected from its CRS), a PMTiles archive (`pmtiles://…`) or an MBTiles file (`mbtiles://…`); unused with a
    /// `loader`
    #[api(required)]
    pub url: String,
    /// The colors of a COG of one sample (elevations, a simulation's values): `[[value, color], …]` in its units (default
    /// grey between the least and greatest values of its coarsest overview; bytes grey as they are)
    #[api(ts = "Ramp")]
    pub ramp: Option<Page>,
    /// The CRS of a COG whose CRS is not built in (`proj4('EPSG:2056')`, or a name registered)
    #[api(ts = "CrsLike")]
    pub crs: Option<Page>,
    /// Tile grid of `url` (default 'mercator'); with 'equirectangular', `minZoom` and `maxZoom` are levels of that grid;
    /// with a `TileGrid`, they are map zooms, by default those its matrices span
    #[api(ts = "RasterGrid")]
    pub grid: Option<Page>,
    /// Shallowest zoom of its tiles (default 0)
    pub min_zoom: Option<u32>,
    /// Deepest zoom of its tiles (default 19): a deeper view shows these stretched
    pub max_zoom: Option<u32>,
    /// 1 by default
    pub opacity: Option<f32>,
    /// 0 = greyscale, 1 = original colors (the default)
    pub saturation: Option<f32>,
    /// Side of the tiles' textures, pixels (default 256): more for sharper tiles drawn by a `loader`
    pub size: Option<u32>,
    /// Draws each tile instead of fetching `url`: an image of `size` × `size`, null for nothing there; a rejection is
    /// retried like a network error
    #[api(ts = "(z: number, x: number, y: number, signal: AbortSignal) => Promise<ImageBitmap | null>")]
    pub loader: Option<Page>,
    /// The server's blank tiles: answers of 200 for a place without data (white images past an orthophoto's border),
    /// each its byte length and the FNV-1a 64 of its bytes in hexadecimal; such an answer counts as no tile (as a 404),
    /// the coarser tile standing in. Only a body of one of these lengths is hashed
    #[api(ts = "BlankTile[]")]
    pub blank_tiles: Option<Page>,
    /// Credits of the tiles, HTML: shown by the attribution control while the layer is on the map
    pub attribution: Option<String>,
    /// Drawn on the ground (default true); false: only on the 3D layers it is draped on (`Tiles3dOptions.drape`), its
    /// tiles still loaded as the ground's would be: a solar potential on the roofs only
    pub ground: Option<bool>,
    /// Shown within polygons only, or outside them: on the ground and on what it is draped on (`setMask`; default
    /// everywhere)
    #[api(ts = "RasterMask")]
    pub mask: Option<Page>,
    /// Follows the map's time (`setTime`, `play`): `{time}` in `url` replaced by the time it shows, its tiles of the time
    /// before drawn until those of the new one replace them
    pub time: Option<RasterTime>,
}

/// What `RasterLayer.setStyle` changes
#[api(interface)]
pub struct RasterStyle {
    pub opacity: f32,
    /// 0 = greyscale, 1 = original colors
    pub saturation: f32,
}

/// A blank tile of a server (`RasterOptions.blankTiles`)
#[api(interface)]
pub struct BlankTile {
    /// Its byte length
    pub bytes: u32,
    /// The FNV-1a 64 of its bytes, in hexadecimal
    pub fnv1a: String,
}

/// A raster of a series in time (`RasterOptions.time`): the orthophotos of several years, a model's hours
#[api(interface)]
pub struct RasterTime {
    /// The times it has: the one shown is the latest at or before the map's (the first, before them all); without, the
    /// map's time itself, as `format` gives it. Sorted once per `RasterTime` object, so not changed in place: a layer
    /// with other times is made with another object
    #[api(ts = "(Date | number)[]")]
    pub times: Option<Page>,
    /// `{time}` as the server takes it (default the day, `YYYY-MM-DD` in UTC): an ISO time, a year, a layer's name
    #[api(ts = "(time: Date) => string")]
    pub format: Option<Page>,
}
