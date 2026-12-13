//! The feature layers of the public API (`map.addLines`, `map.addCircles`, `map.addFills`), declared once for every
//! binding: what every one of them takes (`FeatureLayerStyle`) and does once added (`FeatureLayer`: its data replaced,
//! its style changed, its features read back as GeoJSON), each one's style and options, the data they take
//! (`FeatureLayerData`, a file `FeatureFile`), and the map's WFS followed (`followWfs`). Never compiled: wasm-facade
//! reads it (`wasm-facade.toml`), isard's TypeScript target writes the classes from it (`data/features.api.ts`) over
//! their hand-written base (`data/features.ts`: the data as the page keeps it, the style sent to the engine).
//!
//! The types these declarations are written with, as Rust says them (isard's targets name them in TypeScript,
//! `scripts/build/api/model.ts`): `Styled<T>` a value for all the features or one for each (a function of its
//! properties, or an expression), `Size` a constant or zoom stops, `Color` a CSS color, `Page` a value only the page
//! holds (a GeoJSON object, a function, a GeoArrow table), its TypeScript type the field's `ts`.
//!
//! The vocabulary of an `api(…)` attribute here:
//!
//! - on a feature layer's class: `class`, `deps` (what its constructor takes first, `"map: GeoMap"`), `options` (the
//!   struct of the map's method's options), `style` (the struct of its style), `method` (the map's method adding it),
//!   `rows` (the geometry its data is read as, and the converter giving the engine's arrays), `engine_add` and
//!   `engine_set` (the engine's calls adding and replacing its geometry, their arguments bound by name to what the
//!   converter gives)
//! - on the class of what every feature layer does (`feature_layers`): `base` (its hand-written base); on its methods:
//!   `setting` (a value kept, its setter and getter; `merge`: the setter takes some of its fields), `send` (the base's
//!   method sending a setting, or doing what the method does), `part` (a field of a setting, set alone), `returns`
//! - on a field: `ts` (its TypeScript type when its Rust type does not say it), `default` (a TypeScript literal),
//!   `engine` and `convert` (an engine call made with the value, through a named converter), `option` (an option of
//!   the layer's creation, kept by the layer, not part of its style), `flatten` (the fields of another declared
//!   struct, as TypeScript's `extends`)
//! - on a layer's style: `style`; on the style every feature layer shares: `defaults` (the name of its defaults'
//!   constant); on a layer's options: `options`
//! - on an enum: `rename_all = "lowercase"` (its variants' names as TypeScript strings); `union` (a type of its own),
//!   its variants' `ts` making it a union of those types, `generics` its type parameters

/// What every feature layer's style starts from
#[api(defaults = "FEATURE_DEFAULTS")]
pub struct FeatureLayerStyle {
    /// Layer opacity, 0 to 1, or zoom stops (a layer fading in past a zoom) (default 1)
    #[api(default = "1")]
    pub opacity: Size,
    /// Zooms the layer shows in: from `minZoom` (included) to `maxZoom` (excluded)
    #[api(default = "0")]
    pub min_zoom: f64,
    /// The zoom the layer stops showing at (excluded)
    #[api(default = "24")]
    pub max_zoom: f64,
    /// Whether the layer shows at all
    #[api(default = "true")]
    pub visible: bool,
    /// Features drawn; the others hidden (default all)
    #[api(ts = "Filter<P> | undefined", default = "undefined")]
    pub filter: Page,
    /// The features shown at the map's time only, by the dates of their properties (default all, whatever the time)
    #[api(ts = "FeatureTime | undefined", default = "undefined")]
    pub time: Page,
    /// Colors of the values given by `setValues`: a feature with a value takes its color here, the others keep theirs
    #[api(ts = "Ramp | undefined", default = "undefined")]
    pub ramp: Page,
}

/// What every feature layer does once added: its features replaced, its style changed, colored by values, filtered,
/// read back as GeoJSON. Its features are numbered in the order of the data: the index `featureAt` and the picking take
#[api(class, feature_layers, base = "FeatureLayerBase")]
impl FeatureLayer {
    /// Resolves once the file given as data (`{ url | bytes | parts, format }`) is read and its features drawn; rejects
    /// when it cannot be read (the console says so too). At once for other data
    #[api(send = "fileRead", returns = "Promise<void>")]
    fn when_loaded() {}

    /// Replaces the features; the style is evaluated again for them. A file is read first, the layer empty until then
    /// (`whenLoaded`)
    #[api(send = "replaceData")]
    fn set_data(#[api(ts = "D")] data: Page) {}

    /// Its style; a change gives some of it, the rest kept. Evaluated again feature by feature: restyling never
    /// touches the geometry
    #[api(setting = "style", merge, send = "sendStyle")]
    fn set_style(#[api(ts = "S")] style: Page) {}

    /// One value per feature (in data order), colored through the style's `ramp`; NaN keeps a feature's color;
    /// undefined: none
    #[api(setting = "values", send = "sendValues")]
    fn set_values(#[api(ts = "Float32Array | undefined")] values: Page) {}

    /// Shows only the features the filter keeps (`setStyle({ filter })`); undefined shows them all
    #[api(part = "style")]
    fn set_filter(#[api(ts = "Filter<P> | undefined")] filter: Page) {}

    /// Shows or hides the layer (`setStyle({ visible })`)
    #[api(part = "style")]
    fn set_visible(visible: bool) {}

    /// The feature of a picked index, in longitudes and latitudes: the one given, or made from a table's or a file's
    /// columns; undefined past the last
    #[api(send = "featureOf", returns = "Feature<P> | undefined")]
    fn feature_at(index: u32) {}

    /// The features, in the order of the data (their index is what the picking returns), in longitudes and latitudes:
    /// those given, or made from a table's or a file's columns
    #[api(send = "featureList", returns = "Feature<P>[]")]
    fn features() {}

    /// The features as a GeoJSON collection in longitudes and latitudes (its export): those given, or made from a
    /// table's or a file's columns
    #[api(send = "featureCollection", returns = "FeatureCollection<P>")]
    fn to_geo_json() {}
}

/// What the lines, circles and fills take as data
#[api(union, generics = "P = Properties")]
pub enum FeatureLayerData {
    /// GeoJSON: a collection, its features, or one feature; in longitudes and latitudes, or in the CRS its `crs`
    /// member names (a WFS's output in Lambert-93)
    #[api(ts = "FeatureData<P>")]
    GeoJson,
    /// A GeoArrow table (apache-arrow's `Table`, of a GeoParquet file too), its geometry column read where it is
    #[api(ts = "GeoArrowTable")]
    GeoArrow,
    /// A file the layer reads itself, off the page (`whenLoaded`)
    #[api(ts = "FeatureFile")]
    File,
}

/// A file of features a layer reads off the page: at a URL, its bytes, or a Shapefile's parts. The layer starts empty
/// and draws its features once read. Written in a module of its own (`file`): the decoding workers read it
#[api(interface, file = "data/files.api.ts", types = "data/files.ts: ShapefileParts")]
pub struct FeatureFile {
    /// Its URL; a Shapefile's: its zip archive, or its `.shp`, the `.dbf`, `.prj` and `.cpg` beside it fetched too
    pub url: Option<String>,
    /// Its bytes (a `File` dropped, read); a Shapefile's: its zip archive
    #[api(ts = "Uint8Array | ArrayBuffer")]
    pub bytes: Option<Page>,
    /// A Shapefile's parts, given one by one
    #[api(ts = "ShapefileParts")]
    pub parts: Option<Page>,
    pub format: FeatureFileFormat,
    /// The CRS of its coordinates, over the one the file names (a GeoJSON's `crs`, a Shapefile's `.prj`); a CSV's and a
    /// KML's default longitudes and latitudes. One isard cannot place: `registerCrs` names it, then its name
    #[api(ts = "CrsLike")]
    pub crs: Option<Page>,
    /// A CSV's column of longitudes (or x), default the first named lon, lng, long, longitude or x
    pub lon: Option<String>,
    /// A CSV's column of latitudes (or y), default the first named lat, latitude or y
    pub lat: Option<String>,
    /// A CSV's column of WKT geometries (`POINT (2.35 48.85)`), over `lon` and `lat`; default the first named wkt,
    /// geometry, geom or the_geom
    pub wkt: Option<String>,
    /// A CSV's separator, default the one of `,`, `;` and tab its first line has most of
    pub delimiter: Option<String>,
    /// A TopoJSON's object (default its first), or the Shapefile of that base name in a zip archive holding several
    /// (default the first)
    pub name: Option<String>,
}

/// The formats of the files the feature layers read (`isard_data::features::formats`)
#[api(union, rename_all = "lowercase", file = "data/files.api.ts")]
pub enum FeatureFileFormat {
    Geojson,
    Kml,
    Gpx,
    Csv,
    Topojson,
    Shapefile,
}

/// A line layer's style
#[api(style)]
pub struct LineStyle {
    /// What every feature layer's style has
    #[api(flatten)]
    pub layer: FeatureLayerStyle,
    /// CSS color: `#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()` (default `#000`)
    #[api(default = "'#000'")]
    pub color: Styled<Color>,
    /// CSS pixels (default 1)
    #[api(default = "1")]
    pub width: Styled<Size>,
    /// Dash and gap, in line widths (MapLibre's `line-dasharray`); undefined: solid
    #[api(
        ts = "[dash: number, gap: number] | undefined",
        default = "undefined",
        engine = "setLineDash",
        convert = "dash"
    )]
    pub dash: Option<(f64, f64)>,
}

/// Where the lines' points stand when they have a third coordinate
#[api(rename_all = "lowercase")]
pub enum AltitudeReference {
    /// Metres above the ground
    Ground,
    /// Metres above the sea
    Sea,
}

/// Lines from GeoJSON (line strings, and polygon outlines), styled per feature
#[api(
    class,
    options = "LineOptions",
    style = "LineStyle",
    deps = "map: GeoMap",
    method = "addLines",
    rows = "lines",
    engine_add = "addLines",
    engine_set = "setLines"
)]
impl LineLayer {}

/// What `addLines` takes: the data, the style, the options of the layer's creation
#[api(options)]
pub struct LineOptions {
    /// LineString and MultiLineString features, the rings of Polygon and MultiPolygon features drawn as lines; or a
    /// GeoArrow table of them (`geoarrow.linestring`, `.multilinestring`, `.polygon`, `.multipolygon`, `.wkb`)
    #[api(ts = "FeatureLayerData<P>")]
    pub data: Page,
    /// Lines in space: each point at its third coordinate, metres above the ground (`'ground'`) or above the sea
    /// (`'sea'`; a point without one at 0), hidden by what stands in front of it (a measure from a roof to the street, a
    /// flight path, a cable). Without it, the lines lie on the ground (their third coordinates left out)
    #[api(option)]
    pub altitude_reference: Option<AltitudeReference>,
}

/// How circles face the camera
#[api(rename_all = "lowercase")]
pub enum CircleAlignment {
    /// Discs facing the screen
    Viewport,
    /// Discs lying on the ground
    Map,
}

/// A circle layer's style
#[api(style)]
pub struct CircleStyle {
    /// What every feature layer's style has
    #[api(flatten)]
    pub layer: FeatureLayerStyle,
    /// CSS color (default `#000`)
    #[api(default = "'#000'")]
    pub color: Styled<Color>,
    /// CSS pixels (default 5)
    #[api(default = "5")]
    pub radius: Styled<Size>,
    /// The stroke's CSS color (default `#fff`)
    #[api(default = "'#fff'")]
    pub stroke_color: Styled<Color>,
    /// CSS pixels (default 0)
    #[api(default = "0")]
    pub stroke_width: Styled<Size>,
    /// The share of the circle, its stroke included, its edge fades over, 0 to 1 (MapLibre's `circle-blur`): 0 sharp,
    /// 1 opaque at its center only, a glow; the fill fades into the stroke over the same width (default 0)
    #[api(default = "0", engine = "setCircleBlur")]
    pub blur: f64,
    /// `'viewport'` (default): discs facing the screen; `'map'`: lying on the ground (MapLibre's
    /// `circle-pitch-alignment`)
    #[api(default = "'viewport'", engine = "setCircleAlignment", convert = "is:map")]
    pub alignment: CircleAlignment,
}

/// Discs from GeoJSON points, styled per feature
#[api(
    class,
    options = "CircleOptions",
    style = "CircleStyle",
    deps = "map: GeoMap",
    method = "addCircles",
    rows = "points",
    engine_add = "addCircles",
    engine_set = "setCircles"
)]
impl CircleLayer {}

/// What `addCircles` takes: the data and the style
#[api(options)]
pub struct CircleOptions {
    /// Point and MultiPoint features, or a GeoArrow table of them (`geoarrow.point`, `.multipoint`, `.wkb`)
    #[api(ts = "FeatureLayerData<P>")]
    pub data: Page,
}

/// A fill layer's style
#[api(style)]
pub struct FillStyle {
    /// What every feature layer's style has
    #[api(flatten)]
    pub layer: FeatureLayerStyle,
    /// CSS color (default `#000`)
    #[api(default = "'#000'")]
    pub color: Styled<Color>,
}

/// Filled polygons from GeoJSON (holes included), styled per feature; over the relief they lie on the ground
#[api(
    class,
    options = "FillOptions",
    style = "FillStyle",
    deps = "map: GeoMap",
    method = "addFills",
    rows = "polygons",
    engine_add = "addFills",
    engine_set = "setFills"
)]
impl FillLayer {}

/// What `addFills` takes: the data and the style
#[api(options)]
pub struct FillOptions {
    /// Polygon and MultiPolygon features, or a GeoArrow table of them (`geoarrow.polygon`, `.multipolygon`, `.wkb`)
    #[api(ts = "FeatureLayerData<P>")]
    pub data: Page,
}

/// The WFS the map follows into a feature layer
#[api(class, map_methods)]
impl FollowMethods {
    /// Follows a WFS as the camera moves, as iTowns' `WFSSource`: the features of the tiles in view at one level
    /// (`zoom`, default 15), each a box asked for, cached and handed to `layer` (a fill, line, circle or extrusion
    /// layer) as they arrive; the requests of tiles left behind cancelled (`follow`). The features drawn are the
    /// layer's (`layer.features()`, an extrusion layer's `properties()`). The Géoplateforme's by default (`url` for
    /// another WFS 2.0 with GeoJSON output). Stops with the layer, or with `stop()`.
    /// `map.followWfs(map.addExtrusions({ data: [], height: (p) => p.hauteur ?? 6 }), { typeName: 'BDTOPO_V3:batiment' })`
    #[api(
        send = "startFollow",
        returns = "FollowedWfs",
        generics = "P = Properties",
        python = false
    )]
    fn follow_wfs(#[api(ts = "FollowedLayer<P>")] layer: Page, options: FollowWfsOptions) {}
}

/// What `map.followWfs` takes: the WFS, the level of its tiles, what is kept
#[api(interface)]
pub struct FollowWfsOptions {
    /// The feature type (`BDTOPO_V3:batiment`)
    pub type_name: String,
    /// The service (WFS 2.0, GeoJSON output); default the Géoplateforme's
    pub url: Option<String>,
    /// The level of the tiles asked for, each a box (default 15: some 1.2 km at the latitude of Paris). The tiles of the
    /// view at that level within three times the distance from the camera to the view's center
    pub zoom: Option<u32>,
    /// Features a tile at most (default 5000)
    pub count: Option<u32>,
    /// The CRS of the features asked for (default EPSG:4326; another is reprojected by the layer)
    pub srs_name: Option<String>,
    /// Other parameters of the request (`CQL_FILTER`, `PROPERTYNAME`…)
    #[api(ts = "Record<string, string>")]
    pub params: Option<Page>,
    /// Tiles kept loaded out of view, the least recently seen dropped first (default 64)
    pub kept: Option<u32>,
}
