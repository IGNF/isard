//! The raster layer of the public API (`map.addRaster`), declared once for every binding: its options, its settings and
//! the engine's calls behind them. Never compiled: wasm-facade reads it (`wasm-facade.toml`), isard's TypeScript target
//! writes the class from it (`generated/cartography/raster.ts`) over its hand-written base (`cartography/raster.ts`:
//! where its tiles come from, the map's time it follows, the layer of its mask's polygons), which also holds its
//! converters.

/// Raster tiles (basemaps, overlays): Web Mercator tiles of a URL, or reprojected from another `grid` (longitudes and
/// latitudes, Lambert-93, UTM…), a Cloud-Optimized GeoTIFF, a PMTiles archive or an MBTiles file, or tiles the
/// application draws (`loader`)
#[api(
    class,
    map_layer,
    method = "addRaster",
    description = "raster",
    options = "RasterOptions",
    deps = "map: GeoMap",
    engine_add = "addRaster",
    base = "RasterLayerBase",
    values = "engineValues",
    credits = "attribution",
    file = "cartography/raster.ts",
    converters = "cartography/raster.ts",
    types = "util/color.ts: Ramp; generated/geodesy/geodesy.ts: CrsLike; cartography/raster.ts: EngineSource"
)]
impl RasterLayer {
    /// Shows the layer or hides it: hidden, it is not drawn, not picked and asks for no new tile; what it holds is kept.
    /// A raster layer it masks (`RasterTilesMask`) is still masked, its tiles still loaded for it; a 3D layer it is
    /// draped on (`Drape`) shows without it
    #[api(setting = "visible", engine = "setLayerVisible", default = "options.visible ?? true")]
    fn set_visible(visible: bool) {}

    /// Its opacity and saturation; a change gives one or both, the other kept
    #[api(
        setting = "style",
        convert = "sendStyle",
        merge,
        default = "{ opacity: options.opacity ?? 1, saturation: options.saturation ?? 1 }"
    )]
    fn set_style(style: RasterStyle) {}

    /// Where it shows: within a mask, or outside it (undefined: everywhere); a change of polygons
    /// loads its tiles again; a vector tiles' layer or another raster layer cuts it as it is drawn
    #[api(setting = "mask", convert = "sendMask", companion = "maskChanged")]
    fn set_mask(#[api(ts = "RasterMask | undefined")] mask: Option<Page>) {}

    /// Where its tiles come from, set by its base (another time shown): its tiles shown kept until replaced
    #[api(setting = "source", convert = "sendSource", internal)]
    fn set_source(#[api(ts = "EngineSource | undefined")] source: Option<Page>) {}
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
    /// The CRS of a COG whose CRS is not built in, or of a `grid` whose CRS is not a name (`proj4('EPSG:2056')`, or a
    /// name registered; default the grid's)
    #[api(ts = "CrsLike")]
    pub crs: Option<Page>,
    /// Tile grid of `url` (default 'mercator'); with 'equirectangular', `minZoom` and `maxZoom` are levels of that grid;
    /// with a `TileMatrixSet`, they are map zooms, by default those its matrices span
    #[api(ts = "RasterGrid")]
    pub grid: Option<Page>,
    /// For a `grid` known by its corners alone (an image without a CRS, as a NITF image's): the longitudes and latitudes
    /// of the corners of the grid's unit square (x from 0 to 1 across, y from 0 to -1 down), top left, top right,
    /// bottom right then bottom left, the points between them placed bilinearly: the four corners of MapLibre's image
    /// source (`coordinates`), flattened into eight numbers. The grid's `crs` is then not read
    #[api(ts = "number[]")]
    pub corners: Option<Page>,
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
    /// Shown (default true); `setVisible` after
    pub visible: Option<bool>,
}

/// What `RasterLayer.setStyle` changes
#[api(interface)]
pub struct RasterStyle {
    pub opacity: f32,
    /// 0 = greyscale, 1 = original colors
    pub saturation: f32,
}

/// A raster layer draped on a 3D layer's faces (3D Tiles, extrusions, a vector tiles layer's buildings, models), as
/// Cesium's imagery on 3D Tiles: each point of a face takes the raster's color where it stands (its longitude and
/// latitude, whatever its height)
#[api(interface, types = "generated/cartography/raster.ts: RasterLayer")]
pub struct Drape {
    /// The raster layer, on the same map (with `ground: false`, on the 3D layers only); hidden, it is off the 3D layers
    /// too
    #[api(required, ts = "RasterLayer")]
    pub raster: Page,
    /// 'up': the faces looking up, the roofs (default); 'all': the walls too, the raster stretched down them
    #[api(ts = "'up' | 'all'")]
    pub faces: Option<String>,
    /// 0 to 1 (default 1), times the raster layer's opacity
    pub opacity: Option<f32>,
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

/// The raster layers' counters
#[api(class, map_methods)]
impl RasterMethods {
    /// Tile counters of the raster layers, for diagnostics
    #[api(engine = "stats", returns = "RasterLayerStats[]", python = false)]
    fn stats() {}
}

/// The files of tiles the map adds whole (`archive::layer`): their images as a raster layer, or their vector tiles
/// drawn with the style given or a plain one of their layers' names (`basicStyle`)
#[api(class, map_methods)]
impl ArchiveMethods {
    /// A PMTiles archive (v3) read by range requests: a raster layer of its images, or vector tiles drawn with `style`
    /// (by default a plain style of the archive's layers) with their labels. Its header decides which unless `kind`
    /// says; `url` with or without `pmtiles://`, relative to the page, or a `blob:` URL. `addRaster({ url:
    /// 'pmtiles://…' })` and a style source `pmtiles://…` in `vectorTiles` read archives too
    #[api(
        function = "archiveLayer",
        from = "cartography/archive-layer.ts",
        args = "'pmtiles://'",
        returns = "Promise<RasterLayer | VectorTiles>"
    )]
    fn add_pmtiles(options: ArchiveOptions) {}

    /// An MBTiles file (tiles carried offline in a SQLite file), read in place by range requests of its URL, its pages
    /// as the tiles need them: its images as a raster layer, or its vector tiles drawn with `style` (default a plain
    /// style of its layers), as `addPmtiles`
    #[api(
        function = "archiveLayer",
        from = "cartography/archive-layer.ts",
        args = "'mbtiles://'",
        returns = "Promise<RasterLayer | VectorTiles>"
    )]
    fn add_mbtiles(options: ArchiveOptions) {}

    /// A GeoPackage (rasters and features in one SQLite file, the DGIWG profile's), read in place by range requests of
    /// its URL: its tile tables as raster layers, each reprojected from its own grid and CRS (a CRS that is not built
    /// in read from its WKT). Its feature tables are read by `openGeoPackage(url).features(table)`
    #[api(
        function = "geoPackageLayers",
        from = "cartography/geopackage.ts",
        returns = "Promise<RasterLayer[]>"
    )]
    fn add_geo_package(options: GeoPackageOptions) {}

    /// A NITF file's images (NITF 2.1, STANAG 4545: uncompressed, JPEG blocks, CADRG and CIB frames), each placed by
    /// its corners (`IGEOLO`, or a frame's coverage section) as a raster layer, reprojected as a raster of another
    /// grid is. The file is read whole, its blocks decoded in the map's workers (`isard_layers::xyz::nitf`)
    #[api(
        function = "nitfLayers",
        from = "cartography/nitf-layer.ts",
        returns = "Promise<RasterLayer[]>"
    )]
    fn add_nitf(options: NitfOptions) {}
}

/// What `map.addGeoPackage` takes
#[api(interface)]
pub struct GeoPackageOptions {
    #[api(flatten)]
    pub placement: Placement,
    /// The file's URL (a `blob:` URL of a file dropped on the page)
    #[api(required)]
    pub url: String,
    /// Its tile tables drawn, in this order (default all of them, as the file lists them)
    pub tables: Option<Vec<String>>,
    pub opacity: Option<f32>,
    /// Credits, HTML
    pub attribution: Option<String>,
}

/// What `map.addPmtiles` and `map.addMbtiles` take
#[api(interface, types = "style/style.ts: Style")]
pub struct ArchiveOptions {
    #[api(flatten)]
    pub placement: Placement,
    /// The file's URL (`pmtiles://…`, `mbtiles://…` or not; a `blob:` URL of a file dropped on the page)
    #[api(required)]
    pub url: String,
    /// What the file holds (default from its header or metadata: vector tiles, else images)
    #[api(ts = "'raster' | 'vector'")]
    pub kind: Option<String>,
    /// A MapLibre style for vector tiles (its vector source the file's URL); default `basicStyle` of the file's layers
    #[api(ts = "Style")]
    pub style: Option<Page>,
    pub opacity: Option<f32>,
    /// Texture size of raster tiles (default 256; 512 for the sharper tiles of a 512 px file)
    pub size: Option<u32>,
    /// Credits, HTML (default the file's `attribution` metadata, as text)
    pub attribution: Option<String>,
}

/// What `map.addNitf` takes
#[api(interface)]
pub struct NitfOptions {
    #[api(flatten)]
    pub placement: Placement,
    /// The file's URL (a `blob:` URL of a file dropped on the page)
    #[api(required)]
    pub url: String,
    /// Its images drawn, by their index in the file (default all those with corners)
    #[api(ts = "number[]")]
    pub images: Option<Page>,
    pub opacity: Option<f32>,
    /// Credits, HTML
    pub attribution: Option<String>,
}

/// Tile grid of a raster's URL. 'mercator': Web Mercator (XYZ, WMTS PM), the engine's own. 'equirectangular':
/// longitudes and latitudes (Plate Carrée, EPSG:4326-like), two 256 px tiles side by side at level 0, rows from the
/// north (NASA's Trek WMTS, WorldCRS84Quad). A `TileMatrixSet`: the tile matrices of a WMTS in any CRS (Lambert-93…,
/// `wmtsGrid`, `ogcMapTiles`, `parseTileMatrixSet`), or none for a WMS asked for each tile's box in its CRS. The last
/// two are planned into Web Mercator tiles by the engine, their source tiles fetched together and drawn by the GPU.
#[api(union, rename_all = "lowercase")]
pub enum RasterGrid {
    /// Web Mercator (XYZ, WMTS PM), the engine's own
    Mercator,
    /// Longitudes and latitudes, two tiles side by side at level 0
    Equirectangular,
    /// The tile matrices of a WMTS in any CRS
    #[api(ts = "TileMatrixSet")]
    Matrices(TileMatrixSet),
}

/// Where a raster layer shows (`RasterOptions.mask`): within polygons, or outside them with `outside` (a nautical chart
/// at sea, the polygons the land). GeoJSON polygons (`polygons`), cut by the engine in each tile as it arrives; the
/// polygons of a vector tiles' source layer (`vectorTiles`, `layer`, a `MapLibre` `filter`: a coastline, a municipality),
/// or another raster layer's tiles (`raster`: their alpha, or their altitudes), read by the engine where it draws the layer,
/// on the ground and on the 3D layers it is draped on. With polygons, the tiles the mask leaves wholly out are not fetched
#[api(union)]
pub enum RasterMask {
    /// GeoJSON polygons
    Polygons(PolygonsMask),
    /// The polygons of a vector tiles' source layer
    VectorTiles(VectorTilesMask),
    /// Another raster layer's tiles
    Raster(RasterTilesMask),
}

/// A raster layer shown within GeoJSON polygons (`RasterMask`)
#[api(interface)]
pub struct PolygonsMask {
    /// Polygons in longitudes and latitudes, their holes left out, those that overlap joined: a geometry or features,
    /// other geometries ignored
    #[api(ts = "Geometry | FeatureData")]
    pub polygons: Page,
    /// Shown outside them (default false)
    pub outside: Option<bool>,
}

/// A raster layer shown within the polygons of vector tiles (`RasterMask`)
#[api(interface, types = "cartography/vectortiles.ts: VectorTiles; style/style.ts: Json")]
pub struct VectorTilesMask {
    /// Shown where these tiles' polygons are, drawn as sharp as the ground at each zoom; nothing is shown until they
    /// are loaded
    #[api(ts = "VectorTiles")]
    pub vector_tiles: Page,
    /// The source layer of its polygons (`water`, `landuse`…)
    pub layer: String,
    /// A `MapLibre` filter of its features (`['==', ['get', 'class'], 'ocean']`)
    #[api(ts = "Json")]
    pub filter: Option<Page>,
    /// Shown outside them (default false)
    pub outside: Option<bool>,
}

/// A raster layer shown where another one's tiles are (`RasterMask`)
#[api(interface, types = "generated/cartography/raster.ts: RasterLayer")]
pub struct RasterTilesMask {
    /// Another raster layer of the map: shown where its tiles are opaque; or, with `range`, by its altitudes. Read at
    /// the other layer's own levels, its own mask counted; nothing is shown where the other layer has no tile loaded.
    /// The other layer hidden (`setVisible(false)`) still masks, its tiles loaded for that
    #[api(ts = "RasterLayer")]
    pub raster: Page,
    /// Shown where the other raster's altitudes lie in this range (metres, inclusive): its tiles a relief's PNG in
    /// `encoding` (land and sea from an elevation: `[0, 9000]`)
    #[api(ts = "[min: number, max: number]")]
    pub range: Option<[f64; 2]>,
    /// The other raster's encoding of its altitudes (default 'terrarium')
    pub encoding: Option<PngEncoding>,
    /// Shown outside them (default false)
    pub outside: Option<bool>,
}

/// A table of a GeoPackage, as `gpkg_contents` lists it
#[api(interface)]
pub struct GeoPackageContent {
    /// Its name
    pub table: String,
    /// `'tiles'`, `'features'`, `'2d-gridded-coverage'` (elevations) or another extension's
    pub data_type: String,
    /// Its identifier
    pub identifier: String,
    /// Its description
    pub description: String,
    /// The CRS of its coordinates, an id of the file (`GeoPackage.crs`)
    pub srs_id: f64,
}
