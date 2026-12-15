//! The extrusion layer of the public API (`map.addExtrusions`), declared once for every binding: its style, its options
//! and its methods. Never compiled: wasm-facade reads it (`wasm-facade.toml`), isard's TypeScript target writes the
//! class from it (`city/extrusions.api.ts`) over its hand-written base (`city/extrusions.ts`: the buildings kept by
//! tile, each tile a batch of the engine, the network they are colored by, the raster draped on their roofs).

/// An extruded building's style: its color, its heights, its roof, its facades
#[api(style)]
pub struct ExtrusionStyle {
    #[api(flatten)]
    pub layer: FeatureLayerStyle,
    /// CSS color (default `#e4e1dc`)
    #[api(default = "'#e4e1dc'")]
    pub color: Styled<Color>,
    /// Height of the roof over the ground, metres (default 6)
    #[api(default = "6")]
    pub height: Styled<f64>,
    /// Height of the foot of the walls, metres (default 0)
    #[api(default = "0")]
    pub base: Styled<f64>,
    /// Its roof's shape (default `flat`): one of OpenStreetMap's `roof:shape` (hipped, gabled, pyramidal, mansard; the
    /// others drawn as the nearest of them), or `generated` from its outline (hipped or gabled under 450 m², a mansard
    /// under 3000 m², flat past that). Fitted into the building's height, at most half of it
    #[api(default = "'flat'")]
    pub roof: Styled<String>,
    /// Its roof's height over the walls' top, metres (default: as its slopes make it)
    #[api(default = "Number.NaN")]
    pub roof_height: Styled<f64>,
    /// The walls show their windows: glass by day, some lit at night (default false: only the lit ones)
    #[api(default = "false")]
    pub facades: bool,
}

/// Extruded polygons (buildings), styled per feature like the other feature layers, coming in tiles (or one set): an
/// application loading a tiled source (BD TOPO vector tiles…) hands each tile's buildings to `setTile` and drops them
/// with `removeTile`. Colored by their color, by a value per building through the ramp (water at a building), or by
/// the node values of a network layer (`linkNetwork`: the travel time to each building, recolored with the network)
#[api(
    class,
    options = "ExtrusionOptions",
    style = "ExtrusionStyle",
    deps = "map: GeoMap",
    method = "addExtrusions",
    rows = "polygons",
    base = "ExtrusionLayerBase",
    file = "city/extrusions.api.ts",
    converters = "./extrusions.ts",
    types = "city/extrusions.ts: PolygonArrays, TileKey; networks/network.ts: NetworkLayer"
)]
impl ExtrusionLayer {
    /// Its style; a change gives some of it, the rest kept. A new roof builds its blocks again; the rest is evaluated
    /// again building by building
    #[api(send = "restyle")]
    fn set_style(#[api(ts = "Partial<ExtrusionStyle<P>>")] style: Page) {}

    /// Shows or hides the layer (`setStyle({ visible })`)
    #[api(send = "showing")]
    fn set_visible(visible: bool) {}

    /// Shows only the buildings the filter keeps (`setStyle({ filter })`); undefined shows them all
    #[api(send = "filtering")]
    fn set_filter(#[api(ts = "Filter<P> | undefined")] filter: Page) {}

    /// A raster layer draped on its roofs by default (see `Drape`); undefined: none
    #[api(send = "drapeWith")]
    fn set_drape(#[api(ts = "Drape | undefined")] drape: Page) {}

    /// Replaces the set given as `data`
    #[api(send = "replaceData")]
    fn set_data(#[api(ts = "FeatureData<P>")] data: Page) {}

    /// Adds or replaces the buildings of a tile: GeoJSON, or typed arrays with the properties of each feature
    #[api(send = "putTile")]
    fn set_tile(
        #[api(ts = "TileKey")] key: Page,
        #[api(ts = "FeatureData<P> | { arrays: PolygonArrays; properties: P[] }")] data: Page,
    ) {
    }

    /// Drops the buildings of a tile
    #[api(send = "dropTile")]
    fn remove_tile(#[api(ts = "TileKey")] key: Page) {}

    /// The keys of the tiles held
    #[api(send = "keysOfTiles", returns = "TileKey[]")]
    fn tile_keys() {}

    /// The properties of the features of a tile (or of the data)
    #[api(send = "propertiesOf", returns = "readonly P[]")]
    fn properties(#[api(ts = "TileKey | undefined")] key: Page) {}

    /// The feature of a picked index (its geometry if given as GeoJSON): tiles are numbered one after the other, in the
    /// order they were added
    #[api(send = "featureOf", returns = "Feature<P> | undefined")]
    fn feature_at(index: u32) {}

    /// The tile and the index in it of a picked index
    #[api(send = "tileOf", returns = "{ key: TileKey | undefined; index: number } | undefined")]
    fn tile_at(index: u32) {}

    /// One value per building of a tile (or of the data), colored through the ramp; NaN keeps a building's color
    #[api(send = "putValues")]
    fn set_values(
        #[api(ts = "Float32Array | undefined")] values: Page,
        #[api(ts = "TileKey | undefined")] key: Page,
    ) {
    }

    /// Colors the buildings by the node values of a network layer, recolored with it: each building takes min(value(A)
    /// + cost from A, value(B) + cost from B) from its anchors (`setAnchors`), through the ramp, up to `max` (default
    /// none; above, or unreached: its own color). Undefined: back to the buildings' own values
    #[api(send = "link")]
    fn link_network(
        #[api(ts = "NetworkLayer | undefined")] network: Page,
        #[api(ts = "number | undefined")] max: Option<f64>,
    ) {
    }

    /// Per building of a tile (or of the data): node A, node B, cost from A, cost from B (4 floats each)
    #[api(send = "putAnchors")]
    fn set_anchors(
        #[api(ts = "Float32Array")] anchors: Page,
        #[api(ts = "TileKey | undefined")] key: Page,
    ) {
    }
}

/// What `map.addExtrusions` takes
#[api(options)]
pub struct ExtrusionOptions {
    /// Polygon and MultiPolygon features, as one set (tiles come with `setTile`)
    #[api(ts = "FeatureData<P>", optional)]
    pub data: Page,
    /// A raster layer draped on the roofs (`setDrape`): an ortho or a solar potential
    #[api(ts = "Drape | undefined", option)]
    pub drape: Page,
}
