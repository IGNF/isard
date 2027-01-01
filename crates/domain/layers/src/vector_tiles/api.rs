//! The vector layer of the public API (`vectorTiles().vectors()`), declared once for every binding: its options, its
//! settings and the style properties set by style layer (MapLibre's `setPaintProperty`, `setLayoutProperty`), the
//! engine's calls behind them, and its companions written by hand in TypeScript (`host`). Never
//! compiled: wasm-facade reads it (`wasm-facade.toml`), isard's TypeScript target writes the class from it
//! (`generated/cartography/vectors.ts`), over its hand-written base (`cartography/vectors.ts`).

/// The fills, lines and buildings of a MapLibre style drawn as geometry, tile by tile, instead of into the images of a
/// raster layer: sharp at any zoom and pitch, on the relief, picked by feature, restyled without cutting the tiles
/// again. Made by `VectorTiles.vectors`
#[api(
    class,
    layer,
    options = "VectorsOptions",
    deps = "map: GeoMap, tiles: VectorTiles",
    companions = "VectorLayerCompanions"
)]
impl VectorLayer {
    /// Whether its buildings' walls show their windows: glass by day, some lit at night (only the lit ones without);
    /// its 3D buildings' walls too
    #[api(
        setting = "facades",
        default = "false",
        engine = "setFacades",
        companion = "setFacades"
    )]
    fn set_facades(facades: bool) {}

    /// Its opacity as a whole, from 0 to 1: its fills and lines shown through as one image (what overlaps in it does
    /// not show through), as a raster layer's; its buildings and circles keep theirs
    #[api(setting = "opacity", engine = "setVectorLayerOpacity", default = "1")]
    fn set_opacity(opacity: f32) {}

    /// A raster layer draped on its buildings, their roofs by default (see `Drape`); undefined: none. Its 3D buildings'
    /// too
    #[api(setting = "drape", convert = "sendDrape", companion = "setDrape")]
    fn set_drape(#[api(ts = "Drape | undefined")] drape: Option<Drape>) {}

    /// Changes a paint property of a style layer drawn, as MapLibre's `setPaintProperty` (`null`: back to its
    /// default): an opacity the same for all the features, or a color the same at every zoom too, changes at the next
    /// frame, else the tiles are restyled, not cut again (an outline added or taken away: cut again). An error if the
    /// style, once loaded, has no such layer
    #[api(keyed = "paint", engine = "setVectorPaintProperty")]
    fn set_paint_property(layer: String, name: String, #[api(ts = "Json")] value: Json) {}

    /// Changes a layout property of a style layer drawn (`visibility`: shown or hidden at once), as MapLibre's
    /// `setLayoutProperty` (`null`: back to its default). An error if the style, once loaded, has no such layer
    #[api(keyed = "layout", engine = "setVectorLayoutProperty")]
    fn set_layout_property(layer: String, name: String, #[api(ts = "Json")] value: Json) {}

    /// Changes the filter of a style layer drawn, as MapLibre's `setFilter`: the features of its source layer it draws,
    /// a filter of the style specification (`['==', ['get', 'type'], 'flat']`; `null`: all of them). Its tiles are cut
    /// again, those drawn kept until then. An error if the style, once loaded, has no such layer, or for what is not a
    /// filter (an operator MapLibre does not know): the one it had stays
    #[api(keyed = "filter", engine = "setVectorFilter")]
    fn set_filter(layer: String, #[api(ts = "Json")] filter: Json) {}
}

/// What `VectorTiles.vectors` takes: which style layers are drawn and how, its buildings
#[api(options)]
pub struct VectorsOptions {
    /// The style layers drawn, of those it can draw (fills, lines, circles, buildings, background; default all)
    #[api(ts = "(layer: StyleLayer) => boolean", option)]
    pub layers: Page,
    /// Style layers of the style's source drawn after them, as MapLibre's `addLayer`: a `fill-extrusion` raising
    /// buildings the style draws flat (PLAN IGN's `bati_surf`), a source layer the style leaves out
    #[api(ts = "StyleLayer[]", option)]
    pub extra_layers: Page,
    /// The line layers whose lines glow at night (default: the streets, `isStreet`, said by the engine)
    #[api(ts = "(layer: StyleLayer) => boolean", option)]
    pub streets: Page,
    /// The buildings' roofs: from their data (`roof:shape`, `roof:height`; flat without, the default), generated from
    /// their outline where they have none (hipped, gabled or mansard by size and shape), or all flat
    #[api(ts = "RoofMode", option)]
    pub roofs: Page,
    /// The buildings' walls show their windows: glass by day, some lit at night (default false: only the lit ones)
    #[api(option)]
    pub facades: Option<bool>,
    /// Its opacity as a whole, from 0 to 1 (default 1; `setOpacity`)
    #[api(option)]
    pub opacity: Option<f32>,
    /// A raster layer draped on the buildings' roofs (`setDrape`): an ortho on the city; on the 3D buildings too
    #[api(ts = "Drape | undefined", option)]
    pub drape: Page,
    /// 3D buildings in place of the style's raised ones where they have some: a 3D Tiles tileset (`batiments3d()`: the
    /// IGN's Bâtiments 3D over France) drawn with the layer, removed and moved with it (its `companions`); the style's
    /// buildings left out where the tileset's children cover (their boxes, read from its `tileset.json`, a child that is
    /// a tileset of its own read when a tile meets it), kept elsewhere; their walls' windows with `facades`
    #[api(ts = "Tiles3dOptions", option)]
    pub buildings3d: Page,
}

/// What a vector layer's companions do, written by hand in TypeScript: its 3D buildings, its patterns' places in the
/// icon atlas, the page's side of its tiles' tasks
#[api(host = "VectorLayerCompanions")]
pub trait VectorLayerCompanionsHost {
    /// Resolves once the style is loaded and sent to the engine; rejected if the style fails
    async fn styled();
    /// The quality changed: its tiles as far as the quality reaches
    fn refresh();
    /// Its 3D buildings' walls show their windows or not
    fn set_facades(facades: bool);
    /// The 3D buildings drawn in place of its raised ones (`buildings3d`), undefined without
    #[api(ts = "Tiles3dLayer | undefined")]
    fn buildings3d() -> Option<Tiles3dLayer>;
    /// A raster layer draped on its 3D buildings (undefined: none)
    fn set_drape(#[api(ts = "Drape | undefined")] drape: Option<Drape>);
}

/// The options of `map.vectorTiles`
#[api(interface, types = "style/style.ts: Style")]
pub struct VectorTilesOptions {
    /// A style URL or object (default OpenFreeMap's Positron)
    #[api(ts = "string | Style")]
    pub style: Option<Page>,
    /// Workers preparing the tiles (default cores - 1, 1 to 4). The vector tiles of a map share its workers (and the
    /// source tiles they keep); another count gives these tiles workers of their own
    pub workers: Option<f64>,
    /// Credits of the tiles, shown while its vector layers are on the map (default: OpenFreeMap's for its styles, the
    /// IGN's for PLAN.IGN's)
    pub attribution: Option<String>,
    /// Its layers shown (default true); `setVisible` after
    pub visible: Option<bool>,
    /// @internal The style's `fill-extrusion` layers drawn as flat fills in their color: the map's basemap, a backdrop
    pub flat_buildings: Option<bool>,
}

/// The options of `VectorTiles.labels`
#[api(interface, types = "style/style.ts: StyleLayer")]
pub struct LabelsOptions {
    /// The style's symbol layers shown (default: all)
    #[api(ts = "(layer: StyleLayer) => boolean")]
    pub layers: Option<Page>,
    /// Hidden by the solids before them (the buildings, the trees, the models) and lifted onto the roofs (default: when
    /// these tiles raise buildings; `true` for buildings raised by others, a `<VectorGeometry>` of the same style)
    pub occluded: Option<bool>,
}

/// The options of `VectorTiles.trees`
#[api(interface, types = "style/style.ts: StyleLayer")]
pub struct TreesOptions {
    #[api(flatten)]
    pub placement: Placement,
    /// The style layers whose areas and lines trees stand on
    #[api(ts = "(layer: StyleLayer) => boolean")]
    pub layers: Option<Page>,
    /// Metres between two trees, a layer's own if a function (default 9 in woods, 25 on grass)
    #[api(ts = "number | ((layer: StyleLayer) => number)")]
    pub spacing: Option<Page>,
    /// From this zoom on (default 15)
    pub min_zoom: Option<f64>,
    /// Tiles around the view at most (default 9)
    pub max_tiles: Option<f64>,
    /// Trees in a tile at most (default 30000)
    pub max_trees: Option<f64>,
    /// Trees drawn at most
    pub max_instances: Option<f64>,
    /// The built-in models' colors
    #[api(ts = "Partial<TreeColors>")]
    pub colors: Option<TreeColors>,
    /// Another model than the built-in ones: a glTF binary's URL
    pub url: Option<String>,
    /// Another model than the built-in ones: a glTF binary's bytes
    #[api(ts = "ArrayBuffer | ArrayBufferView<ArrayBuffer>")]
    pub data: Option<Page>,
}

/// The options of `VectorTiles.lamps`
#[api(interface, types = "style/style.ts: StyleLayer")]
pub struct LampsOptions {
    #[api(flatten)]
    pub placement: Placement,
    /// The line layers of the streets lit (default: the roads, as the streets glowing at night)
    #[api(ts = "(layer: StyleLayer) => boolean")]
    pub layers: Option<Page>,
    /// Metres between two lamps along a street (default 30, every other one on its other side)
    pub spacing: Option<f64>,
    /// From this zoom on (default 16)
    pub min_zoom: Option<f64>,
    /// Tiles around the view at most
    pub max_tiles: Option<f64>,
    /// Lamps in a tile at most (default 20000)
    pub max_lamps: Option<f64>,
    /// Lamps drawn at most (default 15000)
    pub max_instances: Option<f64>,
    /// The color of their light at night (CSS; default a warm white)
    pub light: Option<String>,
}

/// The options of `VectorTiles.furniture`
#[api(interface)]
pub struct FurnitureOptions {
    #[api(flatten)]
    pub placement: Placement,
    /// From this zoom on (default 16.5)
    pub min_zoom: Option<f64>,
    /// Tiles around the view at most
    pub max_tiles: Option<f64>,
    /// Pieces in a tile at most (default 20000)
    pub max_objects: Option<f64>,
    /// Pieces drawn at most (default 12000)
    pub max_instances: Option<f64>,
}

/// An image of a sprite's index: its place in the sheet (pixels) and how it is drawn
#[api(interface)]
pub struct SpriteIcon {
    /// How it is drawn
    #[api(flatten)]
    pub image: ImageOptions,
    /// Its left edge in the sheet
    pub x: f64,
    /// Its top edge in the sheet
    pub y: f64,
    /// Its width
    pub width: f64,
    /// Its height
    pub height: f64,
}

/// How an image of the application is drawn (`map.addImage`): `SpriteIcon` without its place
#[api(interface)]
pub struct ImageOptions {
    /// Image pixels per CSS pixel (default 1; 2 in an `@2x` sheet)
    pub pixel_ratio: Option<f64>,
    /// A signed distance field in alpha, drawn in the icon color
    pub sdf: Option<bool>,
    /// Columns that stretch when the icon is fitted to its text (image pixels): the others keep their size
    #[api(ts = "[number, number][]")]
    pub stretch_x: Option<Vec<[f64; 2]>>,
    /// Rows that stretch when the icon is fitted to its text (image pixels): the others keep their size
    #[api(ts = "[number, number][]")]
    pub stretch_y: Option<Vec<[f64; 2]>>,
    /// Where the text goes when the icon is fitted to it: left, top, right, bottom (image pixels)
    #[api(ts = "[number, number, number, number]")]
    pub content: Option<[f64; 4]>,
}
