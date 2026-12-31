//! The page's geometry drawn with its own WGSL (`map.addShaderLayer`) in the public API, declared once for every
//! binding: its options, its settings, its attributes, uniforms and textures by name. Never compiled: wasm-facade reads
//! it (`wasm-facade.toml`), isard's TypeScript target writes the class from it (`generated/layers/shader.ts`); the
//! page's values become the engine's in `layers/shader.ts` (`converters`). The textures and uniforms are a ground
//! layer's (`relief::api`).

/// The page's geometry drawn with its own WGSL among the layers (see `ShaderLayerOptions`); under `before` if given
#[api(
    class,
    map_layer,
    method = "addShaderLayer",
    description = "shader",
    options = "ShaderLayerOptions",
    deps = "map: GeoMap",
    engine_add = "addShaderLayer",
    creation = "shaderCreation",
    file = "layers/shader.ts",
    converters = "layers/shader.ts",
    types = "types.ts: LonLat"
)]
impl ShaderLayer {
    /// Creates or replaces an attribute; a new name or a new size makes the shader again
    #[api(entries = "attributes", convert = "sendAttribute")]
    fn set_attribute(name: String, attribute: ShaderAttribute) {}

    /// Creates or replaces texture `name`
    #[api(entries = "textures", convert = "sendShaderTexture")]
    fn set_texture(name: String, texture: GroundTexture) {}

    /// A uniform declared in `uniforms`: a number, or numbers for vectors and matrices (column major)
    #[api(entries = "uniforms", convert = "sendShaderUniform", declared)]
    fn set_uniform(name: String, #[api(ts = "number | readonly number[]")] value: GroundUniform) {}

    /// Replaces a region of a texture, as `GroundLayer.updateTexture`
    #[api(call = "updateShaderTexture")]
    fn update_texture(
        name: String,
        #[api(ts = "ArrayBufferView")] data: Page,
        #[api(ts = "{ x?: number; y?: number; layer?: number; width: number; height: number }")] region: Page,
    ) {
    }

    /// The vertices of each primitive by their index; undefined: in their order
    #[api(setting = "indices", convert = "sendIndices")]
    fn set_indices(#[api(ts = "ArrayLike<number> | undefined")] indices: Option<Page>) {}

    /// The vertices and instances drawn; undefined: as many as the attributes hold
    #[api(setting = "counts", convert = "sendCounts", fields = "vertices, instances")]
    fn set_counts(#[api(ts = "{ vertices?: number | undefined; instances?: number | undefined }")] counts: Page) {}

    /// The origin of the local frame, moved there; its altitude 0 when left out
    #[api(
        setting = "anchor",
        engine = "setShaderAnchor",
        args = "shaderAnchor",
        created = "lon, lat, altitude"
    )]
    fn set_anchor(#[api(ts = "LonLat")] anchor: LonLat, #[api(default = "0")] altitude: f64) {}

    /// Whether it is drawn
    #[api(
        setting = "visible",
        engine = "setShaderVisible",
        default = "options.visible ?? true"
    )]
    fn set_visible(visible: bool) {}
}

/// An attribute of a shader layer's vertices: `size` numbers a vertex (`f32`, `vec2f`, `vec3f`, `vec4f` in `Vertex`), or
/// an instance (`instanced`)
#[api(interface)]
pub struct ShaderAttribute {
    #[api(ts = "ArrayLike<number>")]
    pub data: Page,
    #[api(ts = "1 | 2 | 3 | 4")]
    pub size: u32,
    pub instanced: Option<bool>,
}

/// What `map.addShaderLayer` takes: the page's WGSL, its geometry, where it stands
#[api(options)]
pub struct ShaderLayerOptions {
    /// WGSL defining `@vertex fn vertex(v: Vertex) -> …` and `@fragment fn fragment(…) -> @location(0) vec4f`. Before it
    /// come:
    ///
    /// - `struct Vertex`: the `attributes` by their names, in their order, then `vertex_index` and `instance_index`;
    /// - `isard_clip(p: vec3f) -> vec4f`: the clip position of a point of the frame at `anchor` (metres east, north,
    ///   up), exact at any zoom, in the view drawn (the camera's, or the sun's for the shadows of a `solid` layer);
    ///   `isard.size` the canvas (device pixels), `isard.time` (seconds), `isard.pixel_ratio`, `isard.zoom`;
    /// - `isard_color(color: vec4f, feature: u32) -> vec4f`: what `fragment` returns, the color (alpha not
    ///   premultiplied), or in the picking pass its feature's (a hit's `index`);
    /// - the `uniforms` (`u.<name>`) and `textures` (globals by their names, `isard_linear` and `isard_nearest`) as a
    ///   ground layer's; the view's WGSL (`view`).
    ///
    /// Names starting with `isard_` are the engine's. Errors are reported in the console and the layer left out.
    #[api(required)]
    pub code: String,
    /// The origin of the local frame
    #[api(required, ts = "LonLat")]
    pub anchor: LonLat,
    /// Its altitude, metres above the ellipsoid as the relief is drawn (times its exaggeration; default 0)
    pub altitude: Option<f64>,
    /// The vertices' attributes (8 at most)
    pub attributes: Option<BTreeMap<String, ShaderAttribute>>,
    /// The vertices of each primitive by their index; none: in their order
    #[api(ts = "ArrayLike<number>")]
    pub indices: Option<Page>,
    /// Vertices drawn when no attribute or index gives them (made in `vertex` from `vertex_index`)
    pub vertices: Option<u32>,
    /// Instances drawn (default as many as the instanced attributes hold, else one)
    pub instances: Option<u32>,
    /// Default `'triangles'`
    #[api(ts = "'triangles' | 'triangle-strip' | 'lines' | 'line-strip' | 'points'")]
    pub topology: Option<Topology>,
    /// Over what is behind by their alpha (`'alpha'`, the default), added to it (`'additive'`), or replacing it
    /// (`'opaque'`)
    #[api(ts = "'alpha' | 'additive' | 'opaque'")]
    pub blend: Option<Blend>,
    /// Solid: hides what is drawn after it, casts the sun's shadows, hides the labels behind it, stands under the
    /// pointer (`surfaceAt`) and in the viewshed (default: opaque only). Always hidden by what stands before it
    pub solid: Option<bool>,
    /// Its back faces left out: the triangles clockwise on screen (default false)
    pub cull: Option<bool>,
    /// Picked (`pickFeature`, the hover), as its feature `isard_color` gives (default false)
    pub pickable: Option<bool>,
    /// Declared once, with their types: `setUniform` changes their values
    pub uniforms: Option<BTreeMap<String, GroundUniform>>,
    /// The textures the code reads, by their names in it: `setTexture` creates or replaces one
    pub textures: Option<BTreeMap<String, GroundTexture>>,
    /// Shown (default true); `setVisible` after
    pub visible: Option<bool>,
}

/// The options of `map.addCustomLayer`
#[api(interface)]
pub struct CustomLayerOptions {
    #[api(flatten)]
    pub placement: Placement,
    /// Shown (default true); `setVisible` after
    pub visible: Option<bool>,
}
