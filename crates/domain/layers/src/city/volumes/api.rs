//! The volume layer of the public API (`map.addVolumes`), declared once for every binding: its style, its options and
//! its questions (`at`, `along`). Never compiled: wasm-facade reads it (`wasm-facade.toml`), isard's TypeScript target
//! writes the class from it (`generated/city/volumes.ts`) over its hand-written base (`city/volumes.ts`: the features
//! handed to the engine in longitudes and latitudes, their floors and ceilings, a track's points with the relief under
//! them).

/// A volume's style: its color, its floor and ceiling, a point's circle and a line's corridor, the edges' outline
#[api(style)]
pub struct VolumeStyle {
    #[api(flatten)]
    pub layer: FeatureLayerStyle,
    /// Layer opacity, 0 to 1, or zoom stops (a layer fading in past a zoom) (default 0.35: translucent)
    #[api(default = "0.35")]
    pub opacity: Size,
    /// CSS color of its walls and caps (default `#1c7ed6`), translucent through `opacity`
    #[api(default = "'#1c7ed6'")]
    pub color: Styled<Color>,
    /// Metres of its floor above `floorReference` (default 0)
    #[api(default = "0")]
    pub floor: Styled<f64>,
    /// Metres of its ceiling above `ceilingReference` (default 1000)
    #[api(default = "1000")]
    pub ceiling: Styled<f64>,
    /// What its floor is measured from (default `'ground'`: a floor at 0 stands on the relief, SFC)
    #[api(default = "'ground'")]
    pub floor_reference: Styled<AltitudeReference>,
    /// What its ceiling is measured from (default `'sea'`; a flight level: `flightLevel`)
    #[api(default = "'sea'")]
    pub ceiling_reference: Styled<AltitudeReference>,
    /// A point's circle, metres (default 1000)
    #[api(default = "1000")]
    pub radius: Styled<f64>,
    /// A line's corridor, metres across (default 1000)
    #[api(default = "1000")]
    pub width: Styled<f64>,
    /// CSS color of the floor's and ceiling's edges along the walls (default the feature's color)
    #[api(ts = "Styled<string, P> | undefined", default = "undefined")]
    pub outline_color: Page,
    /// CSS pixels (default 1.5; 0: none)
    #[api(default = "1.5")]
    pub outline_width: Styled<f64>,
}

/// Volumes between a floor and a ceiling (airspace and safety areas, corridors, range rings): polygons as they are,
/// points as circles of a `radius`, lines as corridors of a `width`, each between its feature's floor and ceiling
/// (metres above the ground, the sea or the ellipsoid; flight levels through `flightLevel`), drawn translucent, hidden by the relief
/// where it stands before them, picked; a point or a track tested against them (`at`, `along`)
#[api(
    class,
    options = "VolumeOptions",
    style = "VolumeStyle",
    deps = "map: GeoMap",
    method = "addVolumes",
    rows = "polygons",
    base = "VolumeLayerBase",
    file = "city/volumes.ts",
    converters = "city/volumes.ts",
    types = "city/volumes.ts: VolumeStretch"
)]
impl VolumeLayer {
    /// The features whose volumes hold a point `[lon, lat, altitude]` (metres above the sea), shown by the filter; a
    /// height above the ground is measured from the relief as the map has it there (0 where it has none)
    #[api(send = "holding", returns = "number[]")]
    fn at(#[api(ts = "Position")] point: Page) {}

    /// The stretches of a track (`[lon, lat, altitude]` points, metres above the sea) inside each volume, in the order
    /// they start: its points tested one by one (`at`)
    #[api(send = "stretches", returns = "VolumeStretch[]")]
    fn along(#[api(ts = "readonly Position[]")] track: Page) {}
}

/// What `map.addVolumes` takes
#[api(options)]
pub struct VolumeOptions {
    /// Polygon and MultiPolygon features as they are, Point and MultiPoint ones as circles of `radius`, LineString and
    /// MultiLineString ones as corridors of `width`
    #[api(ts = "FeatureData<P>")]
    pub data: Page,
}
