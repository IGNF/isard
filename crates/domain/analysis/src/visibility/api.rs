//! The visibility analyses in the public API (`map.setClipVolume`, `map.setViewshed`), declared once for every binding.
//! Never compiled: wasm-facade reads it (`wasm-facade.toml`), isard's TypeScript target writes the methods into
//! `GeoMap`'s generated base (`generated/map.ts`). The objects they take are declared where the engine reads them
//! (`clip::ClipVolume`, `viewshed::ViewshedOptions`).

/// `GeoMap`'s visibility analyses
#[api(class, map_methods)]
impl VisibilityMethods {
    /// Cuts the 3D layers (models, 3D Tiles, extrusions, point clouds) by a volume, a box, a cylinder or a prism on a
    /// polygon: what lies inside it, or outside it (`cut`), the faces the cut opens filled; with `handles`, sized and
    /// moved with the pointer (`'clipvolume'` tells each change). Undefined removes it; an object that is not a
    /// volume (no `shape`, a size missing) throws
    #[api(
        engine = "setClipVolume",
        kept = "clipVolume",
        getter,
        companion = "clipVolumeChanged",
        component = "ClipVolume",
        changed = "clipvolume"
    )]
    fn set_clip_volume(#[api(ts = "ClipVolume | undefined")] volume: ClipVolume) {}

    /// Tints what can be seen from a point and what is hidden from it, within a range, all around or within a cone
    /// (`direction`): the relief, extrusions, 3D Tiles and models hide what lies behind them. The relief within the
    /// observers' ranges is loaded for them, finer near them, wherever the view is (an observer off screen); the
    /// extrusions, 3D Tiles and models only as the map loaded them for its view. On a map without any of them (no
    /// `terrain`, no buildings) nothing hides anything: the whole range is seen. Off
    /// the globe (a flat map, or from zoom 7 looking straight down, up to 10 tilted), neither the Earth's curvature nor
    /// the air's refraction is counted: 10 km away the ground is taken 8 m too high, 50 km away 196 m. Several observers
    /// (16 at most): what any of them sees is seen, what is hidden from all those that reach it is hidden, in the colors
    /// and opacity of the first. Undefined or none removes it; an observer without a `position` as `[longitude, latitude]` or a
    /// color that is not a CSS color throws, the viewshed left as it was
    #[api(engine = "setViewshed", kept = "viewshed", component = "Viewshed", collected)]
    fn set_viewshed(
        #[api(ts = "ViewshedOptions | readonly ViewshedOptions[] | undefined")] observers: ViewshedOptions,
    ) {
    }

    /// Whether a point sees another: the solid scene's depth drawn from the one looking at the other (the relief, the 3D
    /// Tiles, the extrusions, the models; what the map has loaded for its view only: `addLineOfSight` loads the relief
    /// along its line), the first surface in the way placed along the line, the relief's profile under it. As for
    /// `setViewshed`, neither the Earth's curvature nor the air's refraction is counted off the globe. Resolves once
    /// the map has loaded what it was loading, and a frame or two later; nothing drawn (`addLineOfSight` draws one). An
    /// end where no relief is loaded then stands at its height over the altitude 0, or over what a layer draws there,
    /// and the profile has no `ground` there. Rejected after `timeout` milliseconds (default 5000)
    #[api(
        function = "lineOfSight",
        from = "analysis/sight.ts",
        returns = "Promise<LineOfSightResult>",
        python = false
    )]
    fn line_of_sight(
        ends: LineOfSightEnds,
        #[api(ts = "{ timeout?: number | undefined }", optional)] options: Option<Page>,
    ) {
    }

    /// A line of sight drawn in the scene: in one color up to the first surface in the way, in another past it, faint
    /// behind what hides it; the relief along it loaded for it, wherever the view is, and measured again as the tiles
    /// arrive (`measure()` gives what it measured once the map has loaded them)
    #[api(
        function = "addLineOfSight",
        from = "analysis/sight.ts",
        returns = "LineOfSight",
        python = false
    )]
    fn add_line_of_sight(options: LineOfSightOptions) {}
}

/// A point of a line of sight: where it stands, and metres above what is drawn there (the relief, a roof, a mesh)
#[api(alias = "[lon: number, lat: number, height?: number]")]
pub struct SightPoint {
    /// Degrees
    pub lon: f64,
    /// Degrees
    pub lat: f64,
    /// Metres above what is drawn there
    pub height: Option<f64>,
}
