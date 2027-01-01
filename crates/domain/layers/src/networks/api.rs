//! The network layer of the public API (`map.addNetwork`), declared once for every binding: its options (its style's
//! fields among them), its values, costs, edge widths and style, its counts. Never compiled: wasm-facade reads it
//! (`wasm-facade.toml`), isard's TypeScript target writes the class from it (`generated/networks/network.ts`); the page
//! projects its nodes (`networks/network.ts`, `converters`). The engine reads the style (`style::NetworkStyle`)

/// Line network colored by a value per node (travel time, water depth…); `setValues` recolors it in one texture
/// upload
#[api(
    class,
    map_layer,
    method = "addNetwork",
    description = "network",
    options = "NetworkOptions",
    deps = "map: GeoMap",
    engine_add = "addNetwork",
    creation = "networkGeometry",
    file = "networks/network.ts",
    converters = "networks/network.ts",
    types = "generated/wasm/isard_webgpu.js: NetworkStats"
)]
impl NetworkLayer {
    /// Shows the layer or hides it: hidden, it is not drawn, not picked and asks for no new tile; what it holds is kept
    #[api(setting = "visible", engine = "setLayerVisible", default = "options.visible ?? true")]
    fn set_visible(visible: bool) {}

    /// One value per node, in node order; negative (or 1e30 and above) = unreached. Undefined: every node unreached.
    /// Costs one texture upload, drawn next frame
    #[api(setting = "values", engine = "setNetworkValues")]
    fn set_values(#[api(ts = "Float32Array | undefined")] values: Option<Page>) {}

    /// Costs of the edges, A → B then B → A (see `NetworkOptions.costs`), when the way the network is travelled
    /// changes; undefined: values interpolated along the edges. The geometry stays on the graphics card
    #[api(setting = "costs", engine = "setNetworkCosts")]
    fn set_costs(#[api(ts = "Float32Array | undefined")] costs: Option<Page>) {}

    /// Width factor of each edge (undefined: 1 for all)
    #[api(setting = "edgeWidths", engine = "setNetworkScales")]
    fn set_edge_widths(#[api(ts = "Float32Array | undefined")] edge_widths: Option<Page>) {}

    /// How it is drawn; a change gives some of it, the rest kept
    #[api(
        setting = "style",
        engine = "setNetworkStyle",
        merge,
        default = "{ width: options.width ?? 2, max: options.max ?? 1800, contour: options.contour ?? 0, opacity: options.opacity ?? 1, halo: options.halo ?? 0, haloOpacity: options.haloOpacity ?? 0.11, ramp: options.ramp, unreachedColor: options.unreachedColor ?? 'rgba(140, 140, 140, 0.25)', fade: options.fade ?? 0 }"
    )]
    fn set_style(style: NetworkStyle) {}

    /// Pieces in all and drawn in the last frame; undefined once the layer is removed, and while the map waits for a
    /// new engine (the GPU lost)
    #[api(query = "networkStats", returns = "NetworkStats | undefined")]
    fn stats() {}
}

/// What `map.addNetwork` takes: its nodes and edges, their lines and costs, its style
#[api(options)]
pub struct NetworkOptions {
    /// Node coordinates in degrees: lon0, lat0, lon1, lat1…
    #[api(ts = "Float64Array", required)]
    pub nodes: Page,
    /// Edges as node index pairs: a0, b0, a1, b1…
    #[api(ts = "Uint32Array", required)]
    pub edges: Page,
    /// Line of each edge, from A to B: the points of edge e are `points[start[e] .. start[e + 1]]` (lon, lat pairs,
    /// counted in points); with fewer than two points an edge is straight. Default: all straight
    #[api(ts = "{ start: Uint32Array; points: Float64Array }")]
    pub lines: Option<Page>,
    /// Per edge, the cost of travelling it from A to B then from B to A, in value units (Infinity: closed that way;
    /// closed both ways: not drawn). A point along an edge then takes the quickest way there, min(value(A) + cost
    /// from A, value(B) + cost from B), as a travel time does. Without costs, values are interpolated along the edges
    #[api(ts = "Float32Array | undefined")]
    pub costs: Option<Page>,
    /// Width factor of each edge (default 1): rail lines wider than streets
    #[api(ts = "Float32Array | undefined")]
    pub edge_widths: Option<Page>,
    /// Shown (default true); `setVisible` after
    pub visible: Option<bool>,
    #[api(flatten)]
    pub style: NetworkStyle,
}
