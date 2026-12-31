//! The relief and the ground in the public API (`map.setTerrain`, `map.elevationAt`, `map.altitudeAboveSea`,
//! `map.addGround`), declared once for every binding. Never compiled: wasm-facade reads it (`wasm-facade.toml`),
//! isard's TypeScript target writes the methods into `GeoMap`'s generated base (`generated/map.ts`); the options they
//! take are `presets::TerrainOptions`, declared where the engine reads them. Each is one function of the engine for the
//! page and the native application alike (`isard_layers::relief::layer::set_terrain`,
//! `isard_map::map::Map::elevation_at`, `isard_map::map::Map::altitude_above_sea`).

/// `GeoMap`'s relief
#[api(class, map_methods)]
impl ReliefMethods {
    /// Height of the French geoid above the ellipsoid at a position (metres; 0 away from France): what turns an
    /// altitude (NGF-IGN69, IGN78 in Corsica: the BD TOPO's, the RGE ALTI's) into a height above the ellipsoid
    /// (`fitBounds`, `refine`)
    #[api(
        function = "geoidHeight",
        from = "relief/geoid.ts",
        returns = "number",
        python = false
    )]
    fn geoid_height(#[api(ts = "LonLat")] lon_lat: LonLat) {}

    /// Relief under the basemap: true for the body's terrain model (on the Earth the worldwide Terrain Tiles, NASA's
    /// on the Moon and Mars), one of the Earth's models by name (`'ign'`: France, RGE ALTI), its options, or false
    /// (undefined) for none; on another body, its options with a `url`. Network layers are draped on it
    #[api(send = "sendTerrain", option = "terrain")]
    fn set_terrain(
        #[api(
            attribute = "flag",
            ts = "boolean | TerrainModel | TerrainOptions | undefined",
            py = "Any"
        )]
        terrain: TerrainOptions,
    ) {
    }

    /// Height of the relief at a position as the map draws it, in metres (exaggeration included): from the copy of its
    /// tiles the map keeps, as fine as the tiles loaded there; undefined without relief or where none is loaded yet.
    /// Measured from the ellipsoid where the geoid raises the relief (the `geoid` option of `TerrainOptions`, on by
    /// default for the IGN's model: some 44 m more than the altitude above the sea in Paris), else from the zero of its
    /// source. For an altitude above the sea, as maps and signposts give it: `altitudeAboveSea`
    #[api(engine = "elevationAt", returns = "number | undefined")]
    fn elevation_at(#[api(ts = "LonLat", py = "Sequence[float]", spread)] lon_lat: LonLat) {}

    /// Altitude of the relief above the sea at a position, in metres (exaggeration included): `elevationAt` less the
    /// geoid's height where the geoid raises the relief (NGF-IGN69 with the IGN's model in mainland France), the same
    /// value elsewhere; undefined where `elevationAt` is
    #[api(engine = "altitudeAboveSea", returns = "number | undefined")]
    fn altitude_above_sea(#[api(ts = "LonLat", py = "Sequence[float]", spread)] lon_lat: LonLat) {}
}

/// The encodings of altitudes in the colors of PNG tiles
#[api(union)]
pub enum PngEncoding {
    /// Every encoding but the raw floats
    #[api(ts = "Exclude<TerrainEncoding, 'float32'>")]
    Colors(TerrainEncoding),
}

/// The application's fragment shader run over the ground, draped on the relief (water depth, heat maps…: see
/// `GroundOptions`); under `before` if given
#[api(
    class,
    map_layer,
    method = "addGround",
    description = "ground",
    options = "GroundOptions",
    deps = "map: GeoMap",
    engine_add = "addGround",
    creation = "groundCreation",
    file = "relief/ground.ts",
    converters = "relief/ground.ts",
    types = "types.ts: LonLat"
)]
impl GroundLayer {
    /// Creates or replaces a texture of the code's sampler `name`
    #[api(entries = "textures", convert = "sendGroundTexture")]
    fn set_texture(name: String, texture: GroundTexture) {}

    /// A uniform declared in `uniforms`: a number, or numbers for vectors and matrices (column major)
    #[api(entries = "uniforms", convert = "sendGroundUniform", declared)]
    fn set_uniform(name: String, #[api(ts = "number | readonly number[]")] value: GroundUniform) {}

    /// Replaces a region of a texture: `data` holds `width` × `height` texels for (`x`, `y`) of `layer` (2D arrays).
    /// Keep the texture's own `data` up to date too if it must survive the GPU lost (`GeoMap`'s engine made again)
    #[api(call = "updateGroundTexture")]
    fn update_texture(
        name: String,
        #[api(ts = "ArrayBufferView")] data: Page,
        #[api(ts = "{ x?: number; y?: number; layer?: number; width: number; height: number }")] region: Page,
    ) {
    }

    /// Box it shows in, `[west, south, east, north]`: only the ground there is drawn again
    #[api(
        setting = "bounds",
        engine = "setGroundBounds",
        args = "mercatorBox",
        created = "min_x, min_y, max_x, max_y",
        default = "[-180, -85.06, 180, 85.06]"
    )]
    fn set_bounds(#[api(ts = "[west: number, south: number, east: number, north: number]")] bounds: [f64; 4]) {}

    /// Whether it is drawn
    #[api(
        setting = "visible",
        engine = "setGroundVisible",
        default = "options.visible ?? true"
    )]
    fn set_visible(visible: bool) {}
}

/// A texture of a ground layer (see `GroundLayer`): a global of its name in the shader, `texture_2d<f32>` (or `<u32>`,
/// `<i32>` for the integer formats, `texture_2d_array` with `depth`), read with `textureLoad` or sampled with
/// `isard_linear` (`r8`, `rgba8` only) or `isard_nearest`
#[api(interface)]
pub struct GroundTexture {
    /// `r8`, `r8ui`, `r16ui`, `r16i`, `r32ui`, `r32f`, `rg16ui`, `rg32f`, `rgba8`, `rgba8ui`, `rgba16ui`, `rgba32f`
    pub format: String,
    pub width: u32,
    pub height: u32,
    /// Layers of a 2D array; 0 or undefined: a 2D texture
    pub depth: Option<u32>,
    /// Texels row after row (layer after layer), any typed array; undefined: left empty
    #[api(ts = "ArrayBufferView")]
    pub data: Option<Page>,
}

/// A uniform of a ground layer: a number (`f32`), 2 to 4 numbers (`vec2f`…`vec4f`), 9 or 16 (`mat3x3f`, `mat4x4f`,
/// column major), or its WGSL type and value (`{ type: 'u32', value: 3 }`, `vec2i`, `mat2x2f`…)
#[api(union)]
pub enum GroundUniform {
    Number(f64),
    #[api(ts = "readonly number[]")]
    Numbers(Vec<f64>),
    #[api(ts = "{ type: string; value: number | readonly number[] }")]
    Typed(Page),
}

/// What `map.addGround` takes: the page's WGSL over the ground, what it reads
#[api(options)]
pub struct GroundOptions {
    /// WGSL defining `fn ground(offset: vec2f) -> vec4f`: the color of the ground (premultiplied alpha, 0 for nothing)
    /// at `offset`, the Mercator offset of the pixel from `anchor` (times `ISARD_CIRCUMFERENCE`: metres of EPSG:3857),
    /// in 32 bits: exact to the millimetre within some 15 km of the anchor, to 3 cm at 500 km. Its uniforms
    /// (`uniforms`) are read as `u.<name>`, its textures (`textures`) by their names; also there: `isard.zoom`,
    /// `isard.pixel_ratio`. Derivatives (`fwidth`, `textureSample`) before any branch that depends on the pixel (WGSL's
    /// uniformity)
    #[api(required)]
    pub code: String,
    /// Where the offsets are taken from
    #[api(required, ts = "LonLat")]
    pub anchor: LonLat,
    /// Box it shows in, `[west, south, east, north]` (default the world): only the ground there is drawn again
    #[api(ts = "[west: number, south: number, east: number, north: number]")]
    pub bounds: Option<[f64; 4]>,
    /// The textures the code reads, by their names in it: `setTexture` creates or replaces one
    pub textures: Option<BTreeMap<String, GroundTexture>>,
    /// Declared once, with their types: `setUniform` changes their values
    pub uniforms: Option<BTreeMap<String, GroundUniform>>,
    /// Shown (default true); `setVisible` after
    pub visible: Option<bool>,
}
