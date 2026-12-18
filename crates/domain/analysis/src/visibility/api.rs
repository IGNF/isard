//! The visibility analyses in the public API (`map.setClipVolume`), declared once for every binding. Never compiled:
//! wasm-facade reads it (`wasm-facade.toml`), isard's TypeScript target writes the methods into `GeoMap`'s generated
//! base (`map.api.ts`). The objects they take are declared where the engine reads them (`clip::ClipVolume`).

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
        companion = "clipVolumeChanged"
    )]
    fn set_clip_volume(#[api(ts = "ClipVolume | undefined")] volume: ClipVolume) {}
}
