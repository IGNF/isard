//! The feature layers of the public API: lines, circles and fills from GeoJSON or GeoArrow, styled per feature. What
//! every one of them takes (`FeatureLayerStyle`), each one's style and options, the engine's calls behind them

use super::types::{Color, Page, Size, Styled};

/// What every feature layer's style starts from
#[cfg_attr(isard_api, api(defaults = "FEATURE_DEFAULTS"))]
pub struct FeatureLayerStyle {
    /// Layer opacity, 0 to 1, or zoom stops (a layer fading in past a zoom) (default 1)
    #[cfg_attr(isard_api, api(default = "1"))]
    pub opacity: Size,
    /// Zooms the layer shows in: from `minZoom` (included) to `maxZoom` (excluded)
    #[cfg_attr(isard_api, api(default = "0"))]
    pub min_zoom: f64,
    /// The zoom the layer stops showing at (excluded)
    #[cfg_attr(isard_api, api(default = "24"))]
    pub max_zoom: f64,
    /// Whether the layer shows at all
    #[cfg_attr(isard_api, api(default = "true"))]
    pub visible: bool,
    /// Features drawn; the others hidden (default all)
    #[cfg_attr(isard_api, api(ts = "Filter<P> | undefined", default = "undefined"))]
    pub filter: Page,
    /// The features shown at the map's time only, by the dates of their properties (default all, whatever the time)
    #[cfg_attr(isard_api, api(ts = "FeatureTime | undefined", default = "undefined"))]
    pub time: Page,
    /// Colors of the values given by `setValues`: a feature with a value takes its color here, the others keep theirs
    #[cfg_attr(isard_api, api(ts = "Ramp | undefined", default = "undefined"))]
    pub ramp: Page,
}

/// A line layer's style
#[cfg_attr(isard_api, api(style))]
pub struct LineStyle {
    /// What every feature layer's style has
    #[cfg_attr(isard_api, api(flatten))]
    pub layer: FeatureLayerStyle,
    /// CSS color: `#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()` (default `#000`)
    #[cfg_attr(isard_api, api(default = "'#000'", slot = 0))]
    pub color: Styled<Color>,
    /// CSS pixels (default 1)
    #[cfg_attr(isard_api, api(default = "1", slot = 2))]
    pub width: Styled<Size>,
    /// Dash and gap, in line widths (MapLibre's `line-dasharray`); undefined: solid
    #[cfg_attr(
        isard_api,
        api(
            ts = "[dash: number, gap: number] | undefined",
            default = "undefined",
            engine = "setLineDash",
            convert = "dash"
        )
    )]
    pub dash: Option<(f64, f64)>,
}

/// Where the lines' points stand when they have a third coordinate
#[cfg_attr(isard_api, api(rename_all = "lowercase"))]
pub enum AltitudeReference {
    /// Metres above the ground
    Ground,
    /// Metres above the sea
    Sea,
}

/// Lines from GeoJSON (line strings, and polygon outlines), styled per feature
#[cfg(isard_api)]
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
#[cfg_attr(isard_api, api(options))]
pub struct LineOptions {
    /// LineString and MultiLineString features, the rings of Polygon and MultiPolygon features drawn as lines; or a
    /// GeoArrow table of them (`geoarrow.linestring`, `.multilinestring`, `.polygon`, `.multipolygon`, `.wkb`)
    #[cfg_attr(isard_api, api(ts = "FeatureLayerData<P>"))]
    pub data: Page,
    /// Lines in space: each point at its third coordinate, metres above the ground (`'ground'`) or above the sea
    /// (`'sea'`; a point without one at 0), hidden by what stands in front of it (a measure from a roof to the street, a
    /// flight path, a cable). Without it, the lines lie on the ground (their third coordinates left out)
    #[cfg_attr(isard_api, api(option))]
    pub altitude_reference: Option<AltitudeReference>,
}

/// How circles face the camera
#[cfg_attr(isard_api, api(rename_all = "lowercase"))]
pub enum CircleAlignment {
    /// Discs facing the screen
    Viewport,
    /// Discs lying on the ground
    Map,
}

/// A circle layer's style
#[cfg_attr(isard_api, api(style))]
pub struct CircleStyle {
    /// What every feature layer's style has
    #[cfg_attr(isard_api, api(flatten))]
    pub layer: FeatureLayerStyle,
    /// CSS color (default `#000`)
    #[cfg_attr(isard_api, api(default = "'#000'", slot = 0))]
    pub color: Styled<Color>,
    /// CSS pixels (default 5)
    #[cfg_attr(isard_api, api(default = "5", slot = 2))]
    pub radius: Styled<Size>,
    /// The stroke's CSS color (default `#fff`)
    #[cfg_attr(isard_api, api(default = "'#fff'", slot = 1))]
    pub stroke_color: Styled<Color>,
    /// CSS pixels (default 0)
    #[cfg_attr(isard_api, api(default = "0", slot = 3))]
    pub stroke_width: Styled<Size>,
    /// The share of the circle, its stroke included, its edge fades over, 0 to 1 (MapLibre's `circle-blur`): 0 sharp,
    /// 1 opaque at its center only, a glow; the fill fades into the stroke over the same width (default 0)
    #[cfg_attr(isard_api, api(default = "0", engine = "setCircleBlur"))]
    pub blur: f64,
    /// `'viewport'` (default): discs facing the screen; `'map'`: lying on the ground (MapLibre's
    /// `circle-pitch-alignment`)
    #[cfg_attr(
        isard_api,
        api(default = "'viewport'", engine = "setCircleAlignment", convert = "is:map")
    )]
    pub alignment: CircleAlignment,
}

/// Discs from GeoJSON points, styled per feature
#[cfg(isard_api)]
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
#[cfg_attr(isard_api, api(options))]
pub struct CircleOptions {
    /// Point and MultiPoint features, or a GeoArrow table of them (`geoarrow.point`, `.multipoint`, `.wkb`)
    #[cfg_attr(isard_api, api(ts = "FeatureLayerData<P>"))]
    pub data: Page,
}

/// A fill layer's style
#[cfg_attr(isard_api, api(style))]
pub struct FillStyle {
    /// What every feature layer's style has
    #[cfg_attr(isard_api, api(flatten))]
    pub layer: FeatureLayerStyle,
    /// CSS color (default `#000`)
    #[cfg_attr(isard_api, api(default = "'#000'", slot = 0))]
    pub color: Styled<Color>,
}

/// Filled polygons from GeoJSON (holes included), styled per feature; over the relief they lie on the ground
#[cfg(isard_api)]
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
#[cfg_attr(isard_api, api(options))]
pub struct FillOptions {
    /// Polygon and MultiPolygon features, or a GeoArrow table of them (`geoarrow.polygon`, `.multipolygon`, `.wkb`)
    #[cfg_attr(isard_api, api(ts = "FeatureLayerData<P>"))]
    pub data: Page,
}
