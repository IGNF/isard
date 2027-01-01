//! `isard/military`'s layers of the public API, declared once for every binding: the military symbols
//! (`addMilitarySymbols`) and a plan's tactical graphics (`addTacticalGraphics`), each a group of the map's feature
//! layers added with ready-made options, and the contract the symbols' images come through (`MilitarySymbolProvider`).
//! Never compiled: wasm-facade reads it (`wasm-facade.toml`), isard's TypeScript target writes the functions from it
//! (`generated/defense/symbols.ts`, `generated/defense/graphics.ts`, `generated/defense/provider.ts`).

/// A military symbol's image as its provider drew it
#[api(interface, file = "defense/provider.ts")]
pub struct MilitarySymbolImage {
    /// Its width, pixels
    pub width: u32,
    /// Its height, pixels
    pub height: u32,
    /// The pixel of the image that stands on the symbol's point, from its left edge: the frame's center, or the foot
    /// of a headquarters' staff
    pub anchor_x: f64,
    /// That pixel from the image's top edge
    pub anchor_y: f64,
    /// Its pixels, row by row from the top: red, green, blue, alpha (not premultiplied)
    #[api(ts = "Uint8Array | Uint8ClampedArray", required)]
    pub rgba: Vec<u8>,
}

/// The application's military symbols, the contract "SIDC → image": the image of the symbol `sidc` (15 letters or 20
/// digits), `size` pixels across its frame, with its `fields` beside its code (`uniqueDesignation`,
/// `higherFormation`… as the provider names them). Undefined for a code it does not draw: the symbol is absent.
/// Asked once per symbol a layer shows, the image kept among the map's. `milsymbolProvider` makes one of milsymbol
#[api(callback = "MilitarySymbolProvider", file = "defense/provider.ts")]
fn military_symbol_provider(
    sidc: String,
    size: f64,
    #[api(ts = "Record<string, unknown>")] fields: Page,
) -> Option<MilitarySymbolImage> {
}

/// What `addMilitarySymbols` takes: the points, their symbol codes and who draws them
#[api(group_options)]
pub struct MilitarySymbolOptions {
    /// Who draws the symbols: `milsymbolProvider(ms)` for milsymbol (MIT, `import ms from 'milsymbol'`), or the
    /// application's own
    pub provider: MilitarySymbolProvider,
    /// Point features
    #[api(ts = "FeatureData<P>")]
    pub data: Page,
    /// Each point's symbol code: 15 letters (2525C, `SFGPUCI----D---`) or 20 digits (2525D, `10031000141211000000`)
    #[api(ts = "Styled<string, P>")]
    pub sidc: Page,
    /// Each symbol's fields beside its code, as the provider names them: milsymbol's `uniqueDesignation`,
    /// `higherFormation`, `staffComments`…, its colors (`colorMode`, `fill`, `frame`, `monoColor`), its `direction`…
    #[api(ts = "(properties: P, index: number) => Record<string, unknown>")]
    pub symbol: Option<Page>,
    /// The symbols' size: CSS pixels across the frame's icon (default 30)
    pub size: Option<f64>,
    /// Metres over the ground they stand at (default 0)
    #[api(ts = "Styled<number, P>", default = "0")]
    pub height: Page,
    /// As a label's (`SymbolStyle.overlap`): `false` (default) the symbols decluttered, the hidden ones shown as the
    /// camera makes room
    #[api(ts = "Styled<Overlap, P>", default = "false")]
    pub overlap: Page,
}

/// Points drawn as their military symbols (APP-6, MIL-STD-2525): their layer, its icons the images the provider drew
/// for their codes, placed as labels are (decluttered, standing at their height, their anchor on their point)
#[api(
    class,
    layer_group = "addMilitarySymbols",
    generics = "P = Properties",
    options = "MilitarySymbolOptions",
    placement,
    prepare = "militaryIcons",
    converters = "defense/symbols.ts",
    host = "addImage, removeImage",
    file = "defense/symbols.ts",
    types = "generated/cartography/symbols.ts: SymbolLayer; data/features.ts: FeatureData, Styled; generated/types.ts: Overlap; util/geojson.ts: Properties; generated/defense/provider.ts: MilitarySymbolProvider"
)]
impl MilitarySymbols {
    /// The symbols' layer
    #[api(layer = "SymbolLayer<P>", method = "addSymbols", preset = "MilitarySymbolIcons")]
    fn layer() {}
}

/// The symbols' layer: each point's icon the image of its symbol, offset so that the symbol's anchor is on the point
#[api(layer_preset)]
pub struct MilitarySymbolIcons {
    #[api(value = "data")]
    pub data: Page,
    #[api(value = "(_, i) => prepared[i]?.image ?? ''")]
    pub icon: Page,
    #[api(value = "(_, i) => prepared[i]?.offset ?? [0, 0]")]
    pub icon_offset: Page,
    #[api(value = "overlap")]
    pub icon_overlap: Page,
    #[api(value = "height")]
    pub height: Page,
}

/// What `addTacticalGraphics` takes beside the graphics
#[api(group_options)]
pub struct TacticalGraphicsOptions {
    /// The lines' width, CSS pixels (default 2.5)
    #[api(default = "2.5")]
    pub width: f64,
    /// The filled arrows' opacity (default 0.35)
    #[api(default = "0.35")]
    pub fill_opacity: f64,
    /// The labels' size, CSS pixels (default 13)
    #[api(default = "13")]
    pub text_size: f64,
}

/// Tactical graphics (`tacticalGraphic`, `mergeTactical`) on the map: their arrows filled, their lines in their
/// colors (dashed when planned), their labels in their colors on a white halo
#[api(
    class,
    layer_group = "addTacticalGraphics",
    data = "graphic: TacticalGraphic",
    options = "TacticalGraphicsOptions",
    file = "defense/graphics.ts",
    types = "generated/cartography/symbols.ts: SymbolLayer; generated/data/features.ts: FillLayer, LineLayer; generated/defense/module.ts: TacticalGraphic, TacticalProperties"
)]
impl TacticalGraphics {
    /// The filled arrows
    #[api(
        layer = "FillLayer<TacticalProperties>",
        method = "addFills",
        preset = "TacticalAreas"
    )]
    fn areas() {}

    /// The current graphics' lines, solid
    #[api(
        layer = "LineLayer<TacticalProperties>",
        method = "addLines",
        preset = "TacticalLines"
    )]
    fn lines() {}

    /// The planned graphics' lines, dashed
    #[api(
        layer = "LineLayer<TacticalProperties>",
        method = "addLines",
        preset = "TacticalPlannedLines"
    )]
    fn planned() {}

    /// The graphics' names and echelons
    #[api(
        layer = "SymbolLayer<TacticalProperties>",
        method = "addSymbols",
        preset = "TacticalLabels"
    )]
    fn labels() {}
}

/// The filled arrows: in their graphic's color
#[api(layer_preset)]
pub struct TacticalAreas {
    #[api(value = "graphic.areas")]
    pub data: Page,
    #[api(value = "(p) => p.color")]
    pub color: Page,
    #[api(value = "fillOpacity")]
    pub opacity: Page,
}

/// The current graphics' lines: solid, in their graphic's color
#[api(layer_preset)]
pub struct TacticalLines {
    #[api(value = "graphic.lines")]
    pub data: Page,
    #[api(value = "(p) => p.color")]
    pub color: Page,
    #[api(value = "width")]
    pub width: Page,
    #[api(value = "(p) => !p.planned")]
    pub filter: Page,
}

/// The planned graphics' lines: dashed
#[api(layer_preset)]
pub struct TacticalPlannedLines {
    #[api(value = "graphic.lines")]
    pub data: Page,
    #[api(value = "(p) => p.color")]
    pub color: Page,
    #[api(value = "width")]
    pub width: Page,
    #[api(value = "[3, 2]")]
    pub dash: Page,
    #[api(value = "(p) => p.planned")]
    pub filter: Page,
}

/// The labels: in their graphic's color on a white halo, never hidden by another label
#[api(layer_preset)]
pub struct TacticalLabels {
    #[api(value = "graphic.labels")]
    pub data: Page,
    #[api(value = "(p) => p.text")]
    pub text: Page,
    #[api(value = "textSize")]
    pub size: Page,
    #[api(value = "(p) => p.color")]
    pub color: Page,
    #[api(value = "'#fff'")]
    pub halo_color: Page,
    #[api(value = "2")]
    pub halo_width: Page,
    #[api(value = "'allow'")]
    pub overlap: Page,
}
