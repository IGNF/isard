//! The model layer of the public API (`map.addModels`), declared once for every binding: its options, its settings and
//! the engine's calls behind them. Never compiled: wasm-facade reads it (`wasm-facade.toml`), isard's TypeScript target
//! writes the class from it (`generated/city/models.ts`); the numbers the engine takes are made by
//! `city/model-numbers.ts` (`converters`).

/// A model (glTF, COLLADA, IFC) drawn at positions, in one instanced draw; `pickFeature` gives the feature's index (an
/// IFC model's element, with its properties)
#[api(
    class,
    map_layer,
    method = "addModels",
    description = "models",
    options = "ModelOptions",
    deps = "map: GeoMap",
    engine_add = "addModels",
    creation = "modelFile",
    release,
    file = "city/models.ts",
    converters = "city/model-numbers.ts"
)]
impl ModelLayer {
    /// Shows the layer or hides it: hidden, it is not drawn, not picked and asks for no new tile; what it holds is kept
    #[api(
        setting = "visible",
        engine = "setLayerVisible",
        default = "options.visible ?? true",
        companion = "visibilityChanged"
    )]
    fn set_visible(visible: bool) {}

    /// Where and how each instance stands; set again: moved, added, removed, the file staying on the GPU. Undefined:
    /// the model where its file places it (an IFC file's place), nowhere for a file that does not say
    #[api(setting = "instances", convert = "sendInstances")]
    fn set_instances(#[api(ts = "readonly ModelInstance[] | Float64Array | undefined")] instances: Option<Page>) {}

    /// An IFC model's storeys shown, from the lowest up to this one (an index of `getIfc().storeys`), those above not
    /// drawn nor picked; undefined: all
    #[api(setting = "storeys", engine = "setModelStoreys")]
    fn set_storeys(#[api(ts = "number | undefined")] storeys: Option<u32>) {}

    /// Its glow at night: the part of the model from `from` metres above its foot (a street lamp's head) lit in a CSS
    /// color; undefined: none
    #[api(setting = "glow", convert = "sendGlow")]
    fn set_glow(#[api(ts = "ModelGlow | undefined")] glow: Option<ModelGlow>) {}

    /// The feature of the model highlighted (an IFC model's element, `hit.index` of a pick), amber by default;
    /// undefined: none
    #[api(setting = "highlight", convert = "sendHighlight")]
    fn set_highlight(#[api(ts = "ModelHighlight | undefined")] highlight: Option<ModelHighlight>) {}

    /// A raster layer draped on its faces looking up by default (see `Drape`); undefined: none
    #[api(setting = "drape", convert = "sendDrape", relink)]
    fn set_drape(#[api(ts = "Drape | undefined")] drape: Option<Drape>) {}

    /// The clip of the model's animations played (`ModelAnimation`), from its start when set; undefined: the model at
    /// rest
    #[api(setting = "animation", convert = "sendAnimation")]
    fn set_animation(#[api(ts = "ModelAnimation | undefined")] animation: Option<ModelAnimation>) {}

    /// Where instance `index` stands now (on its path at the map's time): its longitude and latitude, its altitude and
    /// heading; undefined for none (a camera following a vehicle: `map.follow`)
    #[api(
        query = "modelInstance",
        convert = "positionOf",
        returns = "ModelPosition | undefined"
    )]
    fn get_instance_position(index: u32) {}

    /// An IFC model's summary once its first storey has arrived: where the file places it, its storeys from the lowest
    /// up (their elements), its elements (their properties read when one is picked); undefined for another model, or
    /// before
    #[api(query = "modelIfc", convert = "ifcOf", returns = "IfcSummary | undefined")]
    fn get_ifc() {}

    /// @internal The feature picked (`pickFeature`, 'hoverfeature'): an IFC model's element, its IFC class, name and
    /// storey (`pickFeature` adds its properties, read from its file then: its attributes, its property and quantity
    /// sets); undefined for another model
    #[api(query = "modelFeature", convert = "featureOf", returns = "Feature | undefined")]
    fn feature_at(index: u32) {}
}

/// What `map.addModels` takes: the model's file, its instances, how they are drawn
#[api(options)]
pub struct ModelOptions {
    /// URL of the model's file: a glTF binary (`.glb`: meshes, textures, Draco, meshopt, KTX2, as in 3D Tiles), a
    /// COLLADA document (`.dae`, `format: 'collada'`) with its textures next to it, or an IFC file (`.ifc`, `format:
    /// 'ifc'`); or its bytes (`data`)
    #[api(option)]
    pub url: Option<String>,
    /// A model isard makes, in place of a file: a broadleaved tree or a conifer, about 10 and 11 metres high
    /// (`'broadleaved'`, `'conifer'`; `'broadleaved-far'`, `'conifer-far'` simplified, for thousands far away), a street
    /// lamp (`'lamp'`, its head from 4.6 metres up), a bus shelter, a waste basket, a post box, a Wallace fountain,
    /// bicycle racks, a bench (`'shelter'`, `'bin'`, `'postbox'`, `'fountain'`, `'rack'`, `'bench'`); low-poly and
    /// flat-shaded, as the basemap's trees, lamps and furniture
    #[api(
        ts = "'broadleaved' | 'conifer' | 'broadleaved-far' | 'conifer-far' | 'lamp' | 'shelter' | 'bin' | 'postbox' | 'fountain' | 'rack' | 'bench'",
        option
    )]
    pub built_in: Option<String>,
    /// A built-in tree's colors in place of its own (sRGB, RGBA from 0 to 1): its trunk's, its crown's
    #[api(ts = "BuiltInColors | undefined", option)]
    pub colors: Option<BuiltInColors>,
    /// The bytes of the file, in place of a URL (a COLLADA document's textures then given by `images`)
    #[api(ts = "ArrayBuffer | ArrayBufferView<ArrayBuffer>", option)]
    pub data: Option<Page>,
    /// With `data` in `format: 'collada'`, the bytes of its textures by their paths as the document writes them (a
    /// texture not given leaves its material its color)
    #[api(ts = "Record<string, ArrayBuffer | ArrayBufferView<ArrayBuffer>>", option)]
    pub images: Option<Page>,
    /// The file's format: `'glb'` (the default), `'collada'` (SketchUp's, Blender's, the BIM tools' exports: their
    /// meshes in metres, their up axis turned, their materials' colors, transparencies and textures; lights, cameras,
    /// animations and skins left out) or `'ifc'` (the BIM tools' own: Revit, ArchiCAD, Tekla, Allplan, Bonsai; its
    /// geometry meshed by web-ifc in the decoding workers, on the web only; its storeys, elements, properties and place
    /// read by isard: `getIfc`, `storeys`, its elements picked with their properties)
    #[api(ts = "'glb' | 'collada' | 'ifc'", option)]
    pub format: Option<String>,
    /// With `format: 'ifc'`, the folder of web-ifc's `web-ifc-api.js` and `web-ifc.wasm` (ending with `/`; default
    /// jsDelivr's web-ifc 0.0.78): self-hosted for offline or locked-down networks (`setAllowedOrigins` checks it)
    #[api(option)]
    pub web_ifc: Option<String>,
    /// What the altitudes are above: `'ground'` (the relief, the default), `'sea'` (the geoid, where the relief draws the
    /// sea level) or `'ellipsoid'`
    #[api(option)]
    pub altitude_reference: Option<AltitudeReference>,
    /// Where and how each instance stands (`setInstances`): or their numbers packed, seven each (longitude, latitude,
    /// altitude, heading, pitch, roll, scale), as the layers placing thousands of trees send them. None: one where the
    /// file places it (an IFC file's place: its heading, its elevation above the sea, or on the ground with
    /// `altitudeReference: 'ground'`)
    #[api(ts = "readonly ModelInstance[] | Float64Array | undefined")]
    pub instances: Option<Page>,
    /// An IFC model's storeys shown from the lowest up to this one (`setStoreys`); none: all
    pub storeys: Option<u32>,
    /// Its glow at night (`setGlow`)
    #[api(ts = "ModelGlow | undefined")]
    pub glow: Option<ModelGlow>,
    /// A feature highlighted (`setHighlight`)
    #[api(ts = "ModelHighlight | undefined")]
    pub highlight: Option<ModelHighlight>,
    /// A raster layer draped on the faces looking up (`setDrape`): an ortho on the roofs of a city's models
    #[api(ts = "Drape | undefined")]
    pub drape: Option<Drape>,
    /// A clip of its animations played (`setAnimation`); none: the model at rest
    #[api(ts = "ModelAnimation | undefined")]
    pub animation: Option<ModelAnimation>,
    /// Shown (default true); `setVisible` after
    pub visible: Option<bool>,
}

/// Where and how a model stands
#[api(interface)]
pub struct ModelInstance {
    /// Where it stands; along its `path` instead when it has one
    #[api(ts = "LonLat")]
    pub lon_lat: Option<[f64; 2]>,
    /// Moves along it at the map's time, its heading the path's bearing (plus its own `heading`: a model whose front is
    /// not glTF's +Z), turning smoothly at its points
    pub path: Option<ModelPath>,
    /// Metres above the ground (or the sea, or the ellipsoid: the layer's `altitudeReference`); 0 by default
    pub altitude: Option<f64>,
    /// Degrees clockwise from the north of the model's front (glTF +Z); 0 by default
    pub heading: Option<f64>,
    /// Degrees, nose up
    pub pitch: Option<f64>,
    /// Degrees, right side down
    pub roll: Option<f64>,
    /// 1 by default: the model's metres
    pub scale: Option<f64>,
}

/// A path a model moves along, at the map's time (`GeoMap.setTime`, `play`): its points and the times it passes them,
/// in increasing order; before its first time it waits at its first point, after its last it stays at its last
#[api(interface)]
pub struct ModelPath {
    /// Longitude, latitude and an altitude (metres, as the instance's `altitude`; 0 without)
    #[api(ts = "readonly (readonly number[])[]")]
    pub points: Page,
    /// The times it passes them
    #[api(ts = "readonly (Date | number)[]")]
    pub times: Page,
}

/// A clip of the model's animations played (glTF `animations`): its nodes moved, its skins bending its meshes, its
/// morph targets blended at their weights; every instance at the same point of the clip
#[api(interface)]
pub struct ModelAnimation {
    /// The clip, by its name in the file (default its first)
    pub clip: Option<String>,
    /// Seconds of the clip a second (default 1; 0 holds it)
    pub speed: Option<f64>,
    /// At the map's time (`GeoMap.setTime`, `play`: played and stopped with its clock, `speed` seconds of the clip a
    /// second of the map, the clip where the map's time puts it, whenever the layer was made) rather than the frames',
    /// played from the moment it was set (default false)
    pub clock: Option<bool>,
}

/// A built-in tree's colors in place of its own: RGBA from 0 to 1 as the screen shows them (sRGB)
#[api(interface)]
pub struct BuiltInColors {
    /// Its trunk's
    #[api(ts = "[number, number, number, number]")]
    pub trunk: Option<[f64; 4]>,
    /// Its crown's
    #[api(ts = "[number, number, number, number]")]
    pub crown: Option<[f64; 4]>,
}

/// A model's glow at night: the part of it from `from` metres above its foot, lit in `color`
#[api(interface)]
pub struct ModelGlow {
    /// Metres above the model's foot (a street lamp's head)
    pub from: f64,
    /// A CSS color
    pub color: Color,
}

/// A feature of a model highlighted
#[api(interface)]
pub struct ModelHighlight {
    /// The feature's number in the model (`hit.index` of a pick)
    pub feature: f64,
    /// A CSS color (default amber, `#ffb000`)
    pub color: Option<Color>,
}

/// Where an instance of a model stands (`ModelLayer.getInstancePosition`)
#[api(interface)]
pub struct ModelPosition {
    /// Longitude and latitude
    #[api(ts = "LonLat")]
    pub lon_lat: [f64; 2],
    /// Metres above the relief, the sea or the ellipsoid (the layer's `altitudeReference`)
    pub altitude: f64,
    /// Degrees clockwise from north
    pub heading: f64,
}

/// An IFC model's summary (`ModelLayer.getIfc`), read with its file; an element's properties are read when it is picked
/// (`pickFeature`)
#[api(interface)]
pub struct IfcSummary {
    /// Where the file places the model, if it says (`IfcMapConversion` in a CRS isard knows, else `IfcSite`'s position)
    pub place: Option<IfcPlace>,
    /// Its storeys from the lowest up, the elements outside any (the site's) in one of their own at the start
    #[api(ts = "IfcStorey[]")]
    pub storeys: Page,
    /// Its elements (the picked features), by their index
    #[api(ts = "IfcElement[]")]
    pub elements: Page,
}

/// Where an IFC file places its model: its origin's position and height, the way its north faces
#[api(interface)]
pub struct IfcPlace {
    /// Longitude and latitude
    #[api(ts = "LonLat")]
    pub lon_lat: [f64; 2],
    /// Metres above the sea (its map conversion's height, its site's `RefElevation`)
    pub elevation: f64,
    /// Degrees clockwise from the north of the model's north (an instance's `heading`)
    pub heading: f64,
    /// How it is known: its map conversion (exact), or its site's latitude and longitude
    #[api(ts = "'map' | 'site'")]
    pub from: String,
}

/// A storey of an IFC model
#[api(interface)]
pub struct IfcStorey {
    pub name: String,
    /// Metres above the model's origin
    pub elevation: f64,
    /// Its elements' indices
    #[api(ts = "number[]")]
    pub elements: Page,
}

/// An element of an IFC model (a wall, a slab, a window, a stair…)
#[api(interface)]
pub struct IfcElement {
    /// Its IFC class (`IfcWall`, `IfcSlab`, `IfcWindow`…)
    pub class: String,
    pub name: String,
    /// Its storey's index
    pub storey: u32,
}

/// Trees at the points of the application's data
#[api(class, map_methods)]
impl TreeMethods {
    /// Trees at the points of a source that has them (a city's street trees), broadleaved or conifers by their data,
    /// scaled to their height (see `TreeOptions`); the conifers on a layer that goes with the one returned
    #[api(
        function = "addTrees",
        from = "city/trees.ts",
        generics = "P = Record<string, unknown>",
        returns = "ModelLayer",
        python = false
    )]
    fn add_trees(#[api(ts = "TreeOptions<P>")] options: TreeOptions) {}
}

/// Colors of the trees' trunk, of the broadleaved crown and of the conifers' (RGBA from 0 to 1 as the screen shows
/// them, sRGB); each one not given the model's own
#[api(interface)]
pub struct TreeColors {
    /// The trunk's
    #[api(ts = "[number, number, number, number]")]
    pub trunk: [f64; 4],
    /// The broadleaved crown's
    #[api(ts = "[number, number, number, number]")]
    pub crown: [f64; 4],
    /// The conifers' crown's
    #[api(ts = "[number, number, number, number]")]
    pub conifer: [f64; 4],
}

/// The kind of a tree
#[api(union, rename_all = "lowercase")]
pub enum TreeKind {
    /// With leaves
    Broadleaved,
    /// With needles
    Conifer,
}

/// The options of `GeoMap.addTrees`
#[api(interface, generics = "P = Properties")]
pub struct TreeOptions {
    #[api(flatten)]
    pub placement: Placement,
    /// Points (and multipoints): a tree at each
    #[api(ts = "FeatureData<P>")]
    pub data: Page,
    /// A tree's kind (default: its `leaf_type`, else a conifer if its genus is one: `genre`, `genus` or `species`
    /// starting with Pinus, Abies, Picea, Cedrus…)
    #[api(ts = "(properties: P) => TreeKind")]
    pub kind: Option<Page>,
    /// A tree's height, metres (default: its `height`, `hauteur` or `hauteurenm`, else 10)
    #[api(ts = "(properties: P) => number")]
    pub height: Option<Page>,
    /// The models' colors
    #[api(ts = "Partial<TreeColors>")]
    pub colors: Option<TreeColors>,
}
