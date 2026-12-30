//! The symbol layer of the public API (`map.addSymbols`), declared once for every binding: its style, its options, what
//! it does once added (its features replaced, its style changed and read back). Never compiled: wasm-facade reads it
//! (`wasm-facade.toml`), isard's TypeScript target writes the class from it (`generated/cartography/symbols.ts`) over
//! its hand-written base (`cartography/symbols.ts`: the style evaluated for each feature, the labels shaped by the
//! engine, `isard_layers::labels::features`, which places them every frame).

/// A symbol layer's style: what its labels say and how they look, their icons, how they meet the other labels
#[api(style)]
pub struct SymbolStyle {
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
    /// Features labelled; the others not (default all)
    #[api(ts = "Filter<P> | undefined", default = "undefined")]
    pub filter: Page,
    /// Metres over the ground the label stands at (default 0): on a floor of a building, over a roof
    #[api(default = "0")]
    pub height: Styled<f64>,
    /// The labels hidden by what stands before them on a flat map too: the buildings, trees and models (default false:
    /// drawn over them; in relief, the hills hide them either way). A label in a building then needs its `height` on
    /// its roof
    #[api(default = "false")]
    pub occluded: bool,
    /// The text: a string (`\n` breaks lines) or runs with their own scale and font; empty: no label
    #[api(ts = "Styled<string | TextPart[], P>", default = "''")]
    pub text: Page,
    /// A font of the map's glyphs (default `Noto Sans Regular`; also Bold and Italic with the default glyphs)
    #[api(default = "DEFAULT_FONT")]
    pub font: Styled<String>,
    /// CSS pixels, or zoom stops (default 12)
    #[api(default = "12")]
    pub size: Styled<Size>,
    /// `'point'` (default): horizontal text; `'line'`: along the line at its middle, read left to right, lying on the
    /// ground in a tilted view (a text without an icon)
    #[api(default = "'point'")]
    pub placement: Styled<SymbolPlacement>,
    /// CSS color of the text (default `#000`)
    #[api(default = "'#000'")]
    pub color: Styled<Color>,
    /// CSS color of the halo around the text (default `#fff`)
    #[api(default = "'#fff'")]
    pub halo_color: Styled<Color>,
    /// CSS pixels (default 0)
    #[api(default = "0")]
    pub halo_width: Styled<f64>,
    /// Side of the text at the anchor (default `'center'`)
    #[api(ts = "Styled<Anchor, P>", default = "'center'")]
    pub anchor: Page,
    /// Shift, ems (default [0, 0])
    #[api(ts = "Styled<[x: number, y: number], P>", default = "[0, 0]")]
    pub offset: Page,
    /// Wrapping width, ems (default 10)
    #[api(default = "10")]
    pub max_width: Styled<f64>,
    /// Ems (default 1.2)
    #[api(default = "1.2")]
    pub line_height: Styled<f64>,
    /// Shown even where it overlaps other labels, and hiding none (MapLibre's allow-overlap and ignore-placement);
    /// `'allow'`: shown even where it overlaps, still hiding the labels after it; `'ignore'`: shown only where it fits,
    /// hiding none (default false)
    #[api(ts = "Styled<Overlap, P>", default = "false")]
    pub overlap: Page,
    /// Its icon shown without it where the text does not fit (default false)
    #[api(default = "false")]
    pub text_optional: Styled<bool>,
    /// An image of the map (`map.addImage`); empty: none (default)
    #[api(default = "''")]
    pub icon: Styled<String>,
    /// Scale of the image, or zoom stops (default 1)
    #[api(default = "1")]
    pub icon_size: Styled<Size>,
    /// Side of the icon at the anchor (default `'center'`)
    #[api(ts = "Styled<Anchor, P>", default = "'center'")]
    pub icon_anchor: Page,
    /// Shift, CSS pixels at size 1 (default [0, 0])
    #[api(ts = "Styled<[x: number, y: number], P>", default = "[0, 0]")]
    pub icon_offset: Page,
    /// Degrees, clockwise (default 0)
    #[api(default = "0")]
    pub icon_rotate: Styled<f64>,
    /// `'viewport'`: facing the screen; `'map'`: turning with the map, along its line when placed on one; `'auto'`
    /// (default): `'map'` with the `'line'` placement
    #[api(default = "'auto'")]
    pub icon_rotation_alignment: Styled<IconRotationAlignment>,
    /// As `overlap`, for the icon (default false)
    #[api(ts = "Styled<Overlap, P>", default = "false")]
    pub icon_overlap: Page,
    /// The text shown without it where the icon does not fit (default false)
    #[api(default = "false")]
    pub icon_optional: Styled<bool>,
    /// Stretched around its text: its width, its height, both (a road shield; `'none'` by default)
    #[api(default = "'none'")]
    pub icon_text_fit: Styled<IconTextFit>,
    /// Room around the text of a fitted icon: top, right, bottom, left (CSS pixels, default 0)
    #[api(
        ts = "Styled<[top: number, right: number, bottom: number, left: number], P>",
        default = "[0, 0, 0, 0]"
    )]
    pub icon_text_fit_padding: Page,
    /// Color of a signed distance field image (default black)
    #[api(default = "'#000'")]
    pub icon_color: Styled<Color>,
    /// 0 to 1 (default 1)
    #[api(default = "1")]
    pub icon_opacity: Styled<f64>,
}

/// Where a label's text goes on its feature (MapLibre's `symbol-placement`)
#[api(rename_all = "lowercase")]
pub enum SymbolPlacement {
    /// Horizontal, at the feature's points, the middle of its lines, the center of its polygons
    Point,
    /// Along the line at its middle, kept upright
    Line,
}

/// How an icon turns (MapLibre's `icon-rotation-alignment`)
#[api(rename_all = "lowercase")]
pub enum IconRotationAlignment {
    /// Turning with the map
    Map,
    /// Facing the screen
    Viewport,
    /// `map` with the `line` placement, `viewport` otherwise
    Auto,
}

/// How an icon is stretched around its text (MapLibre's `icon-text-fit`)
#[api(rename_all = "lowercase")]
pub enum IconTextFit {
    None,
    Width,
    Height,
    Both,
}

/// How a label's text or icon meets the others: `true` shown wherever and hiding none, `'allow'` shown wherever,
/// `'ignore'` hiding none, `false` neither (MapLibre's allow-overlap and ignore-placement)
#[api(union)]
pub enum Overlap {
    /// `true` shown wherever and hiding none, `false` shown where it fits and hiding the labels after it
    #[api(ts = "boolean")]
    Both(bool),
    /// Shown wherever, still hiding the labels after it
    #[api(ts = "'allow'")]
    Allow,
    /// Shown where it fits, hiding none
    #[api(ts = "'ignore'")]
    Ignore,
}

/// Text labels and icons from GeoJSON: at points, at the middle of lines, at the center of polygons, placed by the
/// engine every frame without overlaps (the labels of the top layer first, each layer's in data order), drawn with a
/// halo, standing on the relief. The icons are the map's images (`map.addImage`, a vector basemap's sprite), beside
/// their text or stretched around it
#[api(
    class,
    options = "SymbolOptions",
    style = "SymbolStyle",
    deps = "map: GeoMap",
    method = "addSymbols",
    rows = "points",
    base = "SymbolLayerBase",
    file = "cartography/symbols.ts",
    converters = "cartography/symbols.ts",
    types = "cartography/glyphs.ts: DEFAULT_FONT; map/anchor.ts: Anchor"
)]
impl SymbolLayer {
    /// Replaces the features; their labels are made again
    #[api(send = "replaceData")]
    fn set_data(#[api(ts = "FeatureData<P>")] data: Page) {}

    /// Its style; a change gives some of it, the rest kept. The labels are made again unless only the layer's
    /// opacity, zooms, visibility or occlusion change
    #[api(setting = "style", merge, send = "sendStyle")]
    fn set_style(#[api(ts = "SymbolStyle<P>")] style: Page) {}

    /// Labels only the features the filter keeps (`setStyle({ filter })`); undefined labels them all
    #[api(part = "style")]
    fn set_filter(#[api(ts = "Filter<P> | undefined")] filter: Page) {}

    /// Shows or hides the layer (`setStyle({ visible })`)
    #[api(part = "style")]
    fn set_visible(visible: bool) {}

    /// The features, in the order of the data
    #[api(send = "featureList", returns = "Feature<P>[]")]
    fn features() {}
}

/// A run of a label's text with its own scale and font (`MapLibre`'s `format` with `font-scale` and `text-font`)
#[api(interface)]
pub struct TextPart {
    /// Its characters
    pub text: String,
    /// Its size against the label's (default 1)
    pub scale: Option<f64>,
    /// Its font (default the label's)
    pub font: Option<String>,
}

/// What `map.addSymbols` takes: the data and the style
#[api(options)]
pub struct SymbolOptions {
    /// Point, line and polygon features: a label at each point, at the middle of the longest line, at the center of the
    /// largest polygon
    #[api(ts = "FeatureData<P>")]
    pub data: Page,
}
