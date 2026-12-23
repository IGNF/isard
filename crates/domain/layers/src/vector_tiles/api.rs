//! The vector layer of the public API (`vectorTiles().vectors()`), declared once for every binding: its options, its
//! settings and the style properties set by style layer (MapLibre's `setPaintProperty`, `setLayoutProperty`), the
//! engine's calls behind them, and its companions written by hand in TypeScript until their slices (`host`). Never
//! compiled: wasm-facade reads it (`wasm-facade.toml`), isard's TypeScript target writes the class from it
//! (`cartography/vectors.api.ts`), over its hand-written base (`cartography/vectors.ts`).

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
    /// default): the tiles are restyled, not cut again (an outline added or taken away: cut again). An error if the
    /// style, once loaded, has no such layer
    #[api(keyed = "paint", engine = "setVectorPaintProperty", companion = "restyled")]
    fn set_paint_property(layer: String, name: String, #[api(ts = "Json")] value: Json) {}

    /// Changes a layout property of a style layer drawn (`visibility`: shown or hidden at once), as MapLibre's
    /// `setLayoutProperty` (`null`: back to its default). An error if the style, once loaded, has no such layer
    #[api(keyed = "layout", engine = "setVectorLayoutProperty", companion = "restyled")]
    fn set_layout_property(layer: String, name: String, #[api(ts = "Json")] value: Json) {}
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

/// What a vector layer's companions do, written by hand in TypeScript until their slices take them (draping, 3D
/// Tiles, labels): its 3D buildings, its patterns' places in the icon atlas, the page's side of its tiles' tasks
#[api(host = "VectorLayerCompanions")]
pub trait VectorLayerCompanionsHost {
    /// Resolves once the style is loaded and sent to the engine; rejected if the style fails
    async fn styled();
    /// A style layer's property changed
    fn restyled();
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
