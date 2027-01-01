//! The 3D Tiles layer of the public API (`map.addTiles3d`), declared once for every binding: its options, its settings,
//! its questions to the engine and the waits on it, `addSplats`, and the IGN's Bâtiments 3D ready-made (`Batiments3d`).
//! Never compiled: wasm-facade reads it (`wasm-facade.toml`), isard's TypeScript target writes the class from it
//! (`generated/city/tiles3d.ts`) over its hand-written base (`city/tiles3d.ts`: the error scaled by the map's quality,
//! the features' colors at the map's time), which also holds its converters.

/// Textured meshes in 3D Tiles (photogrammetry, buildings), drawn with depth over the basemap
#[api(
    class,
    map_layer,
    method = "addTiles3d",
    description = "tiles3d",
    python = "description",
    options = "Tiles3dOptions",
    deps = "map: GeoMap",
    engine_add = "addTiles3d",
    base = "Tiles3dLayerBase",
    values = "engineValues",
    file = "city/tiles3d.ts",
    converters = "city/tiles3d.ts",
    types = "generated/wasm/isard_webgpu.js: Tiles3dStats"
)]
impl Tiles3dLayer {
    /// Shows the layer or hides it: hidden, it is not drawn, not picked and asks for no new tile; what it holds is kept
    #[api(setting = "visible", engine = "setLayerVisible", default = "options.visible ?? true")]
    fn set_visible(visible: bool) {}

    /// How its tiles are refined and drawn; a change gives some of it, the rest kept. Its features are colored again
    /// only when `featureColor` or `time` change: every tile asks for its colors then
    #[api(
        setting = "style",
        send = "sendStyle",
        merge,
        default = "{ maxScreenSpaceError: options.maxScreenSpaceError ?? 16, opacity: options.opacity ?? 1, pointSize: options.pointSize, color: options.color, featureColor: options.featureColor, time: options.time }"
    )]
    fn set_style(style: Tiles3dStyle) {}

    /// Whether the walls of its untextured meshes (buildings without their photos, as the IGN's Bâtiments 3D) show
    /// windows, as the vector tiles' buildings do: glass by day, some lit at night. Their faces near vertical are walls,
    /// bays of 3 metres along them and floors of 3.2 metres from the ellipsoid (a mesh tells neither foot nor top)
    #[api(setting = "facades", engine = "setTiles3dFacades", default = "false")]
    fn set_facades(facades: bool) {}

    /// Gaussian splats of one file (a SOG), placed by hand (see `SplatsOptions`): a scene captured in its own axes set
    /// at a position on the globe, turned and scaled; drawn as the splats of 3D Tiles are, blended over the scene; under
    /// `before` if given. A layer of one tile, the file its content and the placement its transform (`city::splats`)
    #[api(adds, options = "SplatsOptions", convert = "splatsOptions", description = "splats")]
    fn add_splats(options: SplatsOptions) {}

    /// A raster layer draped on its meshes, its roofs by default (see `Drape`); undefined: none
    #[api(setting = "drape", convert = "sendDrape", relink)]
    fn set_drape(#[api(ts = "Drape | undefined")] drape: Option<Drape>) {}

    /// Loads the tiles meeting a box to their finest level, before the others and whether the box is in view or not (a
    /// feature framed to be found in them: its finest geometry, its ID); resolved once they are all there. The box stays
    /// so until another one, or `refine(undefined)`. `focus`: a box as `fitBounds` takes it, altitudes in metres above
    /// the ellipsoid; `timeout` (ms, default 30 s): rejected past it. Set again before they are there: resolved at once,
    /// the new box's wait having the last word
    #[api(
        setting = "focus",
        convert = "sendFocus",
        wait = "tiles3dFocusPending",
        ready = "focusLoaded"
    )]
    fn refine(#[api(ts = "FitBox | FitBox['bounds'] | undefined")] focus: Option<Page>) {}

    /// The box of its root tile, once its tileset is read: about the root's bounding sphere, as `fitBounds` takes it (a
    /// tileset of any URL framed: `map.fitBounds(await layer.bounds())`); rejected after `timeout` milliseconds (a
    /// tileset that cannot be read)
    #[api(wait = "tiles3dBounds", ready = "boxOf", returns = "FitBox")]
    fn bounds() {}

    /// Where its tiles stand inside `area` (west, south, east, north, degrees): the ground boxes of its tiles meeting
    /// it, one after the other (west, south, east, north each), down to its external tilesets' children (for the
    /// IGN's Bâtiments 3D, its cities: the vector tiles' buildings left out there, `buildings3d`). Its tilesets meeting
    /// `area` are read whether it is in view or not; rejected after `timeout` milliseconds
    #[api(wait = "tiles3dCoverage", ready = "boxesOf", returns = "number[]")]
    fn coverage(#[api(ts = "[west: number, south: number, east: number, north: number]")] area: Page) {}

    /// The first feature of the tiles drawn whose properties `matches` takes (its ID, its attributes), the finest tiles
    /// first: a feature framed and loaded (`fitBounds`, `refine`) found in them, to show or color (`featureColor`);
    /// undefined if none drawn has it
    #[api(
        query = "tiles3dFind",
        convert = "featureOf",
        returns = "Feature<Record<string, unknown>> | undefined"
    )]
    fn find(#[api(ts = "(properties: Record<string, unknown>) => boolean")] matches: Page) {}

    /// Loading counters; undefined once the layer is removed, and while the map waits for a new engine (the GPU lost)
    #[api(query = "tiles3dStats", returns = "Tiles3dStats | undefined")]
    fn stats() {}

    /// @internal The feature picked (`pickFeature`, 'hoverfeature'): the properties of its feature in the tile
    /// (`EXT_structural_metadata`, a b3dm batch table), none for a mesh without features; its index in the tile as id
    #[api(
        query = "tiles3dFeature",
        convert = "featureOf",
        returns = "Feature<Record<string, unknown>> | undefined"
    )]
    fn feature_at(index: u32) {}
}

/// What `map.addTiles3d` takes: the tileset's URL, how its tiles are refined and drawn
#[api(options)]
pub struct Tiles3dOptions {
    /// URL of a `tileset.json` (3D Tiles 1.0 b3dm, i3dm, cmpt and pnts, 1.1 glb meshes and points, external tilesets),
    /// relative to the page
    #[api(required)]
    pub url: String,
    /// Screen-space error (CSS pixels) above which a tile is refined: 16 by default, lower is finer and heavier
    pub max_screen_space_error: Option<f64>,
    /// 1 by default
    pub opacity: Option<f32>,
    /// Size of the points of point cloud tiles (`.pnts`, glTF points), CSS pixels: 2 by default
    pub point_size: Option<f64>,
    /// A CSS color multiplying the textures of the meshes, the color of the untextured ones (buildings without
    /// textures are light grey without it); none by default
    pub color: Option<String>,
    /// Each feature's color from its properties, in place of `color` (`Tiles3dStyle.featureColor`)
    #[api(ts = "FeatureColor | undefined")]
    pub feature_color: Option<Page>,
    /// Its features shown at the map's time only, by the dates of their properties (`Tiles3dStyle.time`)
    #[api(ts = "FeatureTime | undefined")]
    pub time: Option<Page>,
    /// Its heights are altitudes above the geoid (NGF-IGN69; IGN78 in Corsica), as the IGN's Bâtiments 3D, rather than above the
    /// ellipsoid (3D Tiles as specified): each tile raised by the French geoid, onto the IGN relief (default false)
    pub geoid: Option<bool>,
    /// The walls of its untextured meshes show windows: glass by day, some lit at night (`setFacades`; default false)
    pub facades: Option<bool>,
    /// Its opaque JPEG and PNG textures (a photomesh's) compressed for the GPU in the decoding workers, BC1 or else
    /// ETC1: an eighth of their memory, a slight loss (default true; false keeps them RGBA8, exactly as decoded)
    pub compress_textures: Option<bool>,
    /// A raster layer draped on its meshes (`setDrape`): an ortho or a solar potential on the roofs
    #[api(ts = "Drape | undefined")]
    pub drape: Option<Drape>,
    /// Shown (default true); `setVisible` after
    pub visible: Option<bool>,
}

/// How a 3D Tiles layer's tiles are refined and drawn (`Tiles3dLayer.setStyle`)
#[api(interface)]
pub struct Tiles3dStyle {
    /// Screen-space error (CSS pixels) above which a tile is refined: 16 by default, lower is finer and heavier
    pub max_screen_space_error: f64,
    /// Opacity of the layer, 0 to 1
    pub opacity: f32,
    /// Size of the points of point cloud tiles (`.pnts`, glTF points), CSS pixels: 2 by default
    #[api(ts = "number | undefined")]
    pub point_size: Option<f64>,
    /// A CSS color multiplying the textures of the meshes, the color of the untextured ones (buildings without
    /// textures are light grey without it); none by default
    #[api(ts = "string | undefined")]
    pub color: Option<String>,
    /// Each feature's color from its properties (a building's height, its use: a thematic map), in place of `color`: a
    /// CSS color, or undefined for the layer's. Asked once for each feature of a tile, when the tile is first drawn, and
    /// again for every tile when it changes (in React, keep the same function from one render to the next)
    #[api(ts = "FeatureColor | undefined")]
    pub feature_color: Option<Page>,
    /// Its features shown at the map's time only, by the dates of their properties (default all, whatever the time):
    /// the buildings of a city as it grew
    #[api(ts = "FeatureTime | undefined")]
    pub time: Option<Page>,
}

/// The IGN's Bâtiments 3D as a 3D Tiles layer, ready for `map.addTiles3d`: their heights are altitudes (NGF-IGN69),
/// raised by the geoid onto the IGN relief (`terrain: { model: 'ign' }`: on a flat map, they stand some 40 metres over
/// it); untextured, colored and shaded; picked with their BD TOPO attributes (`cleabs`, `hauteur`, `nature`,
/// `usage_1`…). A beta: its server answers the pages of a few origins only (the IGN's sites, isard's documentation);
/// from another, through a proxy (`url`)
#[api(preset = "batiments3d", entry = "geoplateforme", options = "Tiles3dOptions")]
pub struct Batiments3d {
    /// The IGN's Bâtiments 3D (France, 3D Tiles 1.1): its tileset
    #[api(
        value = "'https://prd-ign-mut-bat3.s3.sbg.io.cloud.ovh.net/tileset.json'",
        constant = "BATIMENTS_3D_URL"
    )]
    pub url: String,
    #[api(value = "true")]
    pub geoid: bool,
    #[api(value = "'#e4e1d8'")]
    pub color: String,
    #[api(value = "16")]
    pub max_screen_space_error: f64,
}

/// A feature's color from its properties and its index in its tile (`Tiles3dStyle.featureColor`)
#[api(callback = "FeatureColor")]
fn feature_color(#[api(ts = "Record<string, unknown>")] properties: Page, feature: u32) -> Option<String> {}
