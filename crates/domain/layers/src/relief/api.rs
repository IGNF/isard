//! The relief in the public API (`map.setTerrain`, `map.elevationAt`), declared once for every binding. Never
//! compiled: wasm-facade reads it (`wasm-facade.toml`), isard's TypeScript target writes the methods into `GeoMap`'s
//! generated base (`map.api.ts`); the options they take are `presets::TerrainOptions`, declared where the engine reads
//! them. Both are one function of the engine for the page and the native application alike
//! (`isard_engine::map::Map::set_terrain`, `Map::elevation_at`).

/// `GeoMap`'s relief
#[api(class, map_methods)]
impl ReliefMethods {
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

    /// Altitude of the relief at a position, in metres (exaggeration included): from the copy of its tiles the map
    /// keeps, as fine as the tiles loaded there; undefined without relief or where none is loaded yet
    #[api(engine = "elevationAt", returns = "number | undefined")]
    fn elevation_at(#[api(ts = "LonLat", py = "Sequence[float]", spread)] lon_lat: LonLat) {}
}

/// The encodings of altitudes in the colors of PNG tiles
#[api(union)]
pub enum PngEncoding {
    /// Every encoding but the raw floats
    #[api(ts = "Exclude<TerrainEncoding, 'float32'>")]
    Colors(TerrainEncoding),
}
