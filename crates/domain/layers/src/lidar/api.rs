//! The point cloud layer of the public API (`map.addPointCloud`), declared once for every binding: its options (its
//! style's fields among them), its style, its questions to the engine, the files of a cloud cut in tiles and the
//! ready-made options (`lidarHd`, `vpcFiles`). Never compiled: wasm-facade reads it (`wasm-facade.toml`), isard's
//! TypeScript target writes the class from it (`generated/lidar/pointclouds.ts`). The engine reads the rest: the format
//! by the URL, the files of a VPC or of `LiDAR HD`, the requests' rate (`layer::Opened`), the style
//! (`style::PointCloudStyle`)

/// A point cloud: a COPC file (LAZ 1.4 with an octree, read by HTTP range requests, as the IGN distributes `LiDAR HD`),
/// many of them (a survey cut in tiles, opened as the camera moves: `files`, or a Virtual Point Cloud listing them,
/// `.vpc`), an EPT or a Potree (1.x, 2.0). `pickFeature` gives a point's attributes. A 3D Tiles point cloud (`.pnts`,
/// glTF points) is a 3D Tiles layer: `addTiles3d`
#[api(
    class,
    map_layer,
    method = "addPointCloud",
    description = "pointcloud",
    options = "PointCloudOptions",
    deps = "map: GeoMap",
    engine_add = "addPointCloud",
    file = "lidar/pointclouds.ts",
    converters = "geodesy/page-crs.ts",
    types = "generated/geodesy/geodesy.ts: CrsLike; generated/wasm/isard_webgpu.js: PointCloudStats, PointCloudInfo, PointCloudPoint"
)]
impl PointCloudLayer {
    /// Shows the layer or hides it: hidden, it is not drawn, not picked and asks for no new tile; what it holds is kept
    #[api(setting = "visible", engine = "setLayerVisible", default = "options.visible ?? true")]
    fn set_visible(visible: bool) {}

    /// How its points are drawn and loaded; a change gives some of it, the rest kept. Its classes' colors and its ramp
    /// go to the GPU's tables, its nodes stay as they are
    #[api(
        setting = "style",
        engine = "setPointCloudStyle",
        merge,
        default = "{ colorBy: options.colorBy, pointSize: options.pointSize ?? 2, maxPointSize: options.maxPointSize ?? 4, sizeMode: options.sizeMode ?? 'adaptive', shape: options.shape ?? 'circle', edl: options.edl ?? false, classifications: options.classifications ?? {}, elevationRange: options.elevationRange, elevationRamp: options.elevationRamp, intensityRange: options.intensityRange, maxScreenSpaceError: options.maxScreenSpaceError ?? 1.5, pointBudget: options.pointBudget ?? 3_000_000 }"
    )]
    fn set_style(style: PointCloudStyle) {}

    /// Loading counters; undefined once the layer is removed, and while the map waits for a new engine (the GPU lost)
    #[api(query = "pointCloudStats", returns = "PointCloudStats | undefined")]
    fn stats() {}

    /// What its first file open says of itself (points, format, CRS, center, altitudes), once its head is read
    #[api(query = "pointCloudInfo", returns = "PointCloudInfo | undefined")]
    fn info() {}

    /// @internal The point picked (`pickFeature`, 'hoverfeature'), its index in its node: a Point at its longitude,
    /// latitude and height, its attributes as properties
    #[api(query = "pointCloudFeature", returns = "Feature<PointCloudPoint> | undefined")]
    fn feature_at(index: u32, #[api(ts = "number | undefined")] node: Option<u32>) {}
}

/// What `map.addPointCloud` takes: its file or its files, what it says of its CRS, its style
#[api(options)]
pub struct PointCloudOptions {
    /// A COPC file (`.copc.laz`), an EPT (its `ept.json`: its nodes' LAZ files beside it), a Potree 2.0 (its
    /// `metadata.json`, `hierarchy.bin` and `octree.bin` beside it), a Potree 1.x (its `cloud.js`), a Virtual Point Cloud
    /// of COPC files (`.vpc`: its files in view opened as with `files`); relative to the page; or `files`. A 3D Tiles
    /// `tileset.json` is refused: `addTiles3d` draws its points
    #[api(option)]
    pub url: Option<String>,
    /// A COPC point cloud cut in tiles (the IGN's `LiDAR HD`: `lidarHd()`, a VPC: `vpcFiles`, or the page's own): each
    /// file in view opened once its footprint counts on screen, as a node of the cloud's tree, all traversed as one (one
    /// point budget, one rate of requests)
    #[api(ts = "PointCloudFiles | PointCloudFilesSource | undefined", option)]
    pub files: Option<Page>,
    /// With a `files` function: the zoom of the cells it is asked for (default 14)
    #[api(option)]
    pub min_zoom: Option<f64>,
    /// The CRS of a COPC file without a WKT, or whose CRS is not built in (`proj4('EPSG:2992')`); else the one its WKT's
    /// EPSG code names, registered (`registerCrs`) or built in
    #[api(ts = "CrsLike | undefined", option, convert = "pageCrs")]
    pub crs: Option<Page>,
    /// Its altitudes are above the geoid (NGF-IGN69; IGN78 in Corsica), raised by the French geoid's height; default for
    /// Lambert-93 and the CC zones, unless the file says them above the ellipsoid
    #[api(option)]
    pub geoid: Option<bool>,
    /// Metres of a unit of z; default the vertical unit of the WKT (a US survey foot…), else that of x and y
    #[api(option)]
    pub vertical_scale: Option<f64>,
    /// Metres added to its altitudes where it stands (after `verticalScale` and the geoid; default 0): a scan not
    /// georeferenced set on the ground, its floor's altitude taken away (`-2.5` for a floor at 2.5 m). Its colors by
    /// altitude (`elevationRange`) and `info()`'s altitudes stay the file's
    #[api(option)]
    pub vertical_offset: Option<f64>,
    /// Requests a second at most: 8 by default for the Géoplateforme (data.geopf.fr allows 10) and a cloud cut in tiles,
    /// no limit elsewhere
    #[api(option)]
    pub requests_per_second: Option<f64>,
    /// Shown (default true); `setVisible` after
    pub visible: Option<bool>,
    /// How its points are drawn and loaded (`setStyle`), each field an option
    #[api(flatten)]
    pub style: PointCloudStyle,
}

/// The page's own files of a point cloud cut in tiles over a cell's box (west, south, east, north): asked for each cell
/// of zoom `minZoom` the view reaches, `signal` aborted once the cell leaves it (`PointCloudOptions.files`)
#[api(callback = "PointCloudFiles")]
async fn point_cloud_files(
    #[api(ts = "[west: number, south: number, east: number, north: number]")] bbox: [f64; 4],
    #[api(ts = "{ signal: AbortSignal }")] options: Page,
) -> Vec<PointCloudFile> {
}

/// Where a point cloud cut in tiles takes its files, read by the engine: a Virtual Point Cloud (`vpcFiles`), or the
/// IGN's `LiDAR HD` (`lidarHd`)
#[api(union)]
pub enum PointCloudFilesSource {
    /// A Virtual Point Cloud: its URL (relative to the page), or itself
    #[api(ts = "{ vpc: string | VirtualPointCloud }")]
    Vpc,
    /// The IGN's `LiDAR HD` over France, its tiles listed by its index's vector tiles
    #[api(ts = "{ lidarHd: true }")]
    LidarHd,
}

/// A Virtual Point Cloud (VPC, as PDAL wrench and QGIS write it): a STAC `ItemCollection` of COPC files, each with its
/// box (degrees: west, south, east, north, or west, south, bottom, east, north, top) and its file (the asset `data`,
/// else the first; relative to the VPC)
#[api(interface)]
pub struct VirtualPointCloud {
    #[api(name = "type", ts = "'FeatureCollection'", required)]
    pub kind: Option<String>,
    #[api(ts = "{ bbox?: number[]; assets: Record<string, { href: string }> }[]", required)]
    pub features: Vec<Page>,
}

/// The IGN's `LiDAR HD` (France, COPC tiles on the Géoplateforme), ready for `map.addPointCloud`: its tiles in view
/// opened as the camera moves, colored by class, shaded by Eye-Dome Lighting
#[api(preset = "lidarHd", entry = "geoplateforme", options = "PointCloudOptions")]
pub struct LidarHd {
    /// The IGN's `LiDAR HD` as the files of a point cloud cut in tiles (`PointCloudOptions.files`)
    #[api(value = "{ lidarHd: true } as const", constant = "lidarHdFiles")]
    pub files: Page,
    #[api(value = "'classification'")]
    pub color_by: PointColor,
    #[api(value = "true")]
    pub edl: Edl,
}

/// A Virtual Point Cloud's files, ready for `map.addPointCloud`: from its URL (relative to the page), or itself; read
/// once by the engine (`isard_layers::lidar::files::vpc`)
#[api(preset = "vpcFiles", options = "PointCloudOptions")]
pub struct VpcFiles {
    #[api(param, ts = "string | VirtualPointCloud")]
    pub vpc: Page,
    #[api(value = "{ vpc }")]
    pub files: Page,
}
