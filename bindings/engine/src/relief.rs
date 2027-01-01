//! The relief's exports: the relief under the raster layers (`setTerrain`), its height at a position (`elevationAt`)
//! and its altitude above the sea there (`altitudeAboveSea`)

use crate::engine::{Engine, ground};
use glam::DVec2;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
impl Engine {
    /// `map.elevationAt`: the relief's altitude at a position (metres, exaggeration included), from the copy of its
    /// tiles kept on the CPU; undefined without relief or where none is loaded (`isard_map::map::Map::elevation_at`)
    #[must_use]
    #[wasm_bindgen(js_name = elevationAt)]
    pub fn elevation_at(&self, lon: f64, lat: f64) -> Option<f64> {
        self.map_view.layered.map.elevation_at(lon, lat)
    }

    /// `map.altitudeAboveSea`: the relief's altitude above the sea at a position (metres, exaggeration included);
    /// undefined where `elevationAt` is (`isard_map::map::Map::altitude_above_sea`)
    #[must_use]
    #[wasm_bindgen(js_name = altitudeAboveSea)]
    pub fn altitude_above_sea(&self, lon: f64, lat: f64) -> Option<f64> {
        self.map_view.layered.map.altitude_above_sea(lon, lat)
    }
}

impl Engine {
    /// The relief's altitude at a Mercator point (metres, exaggeration included), from the copy of its tiles kept on
    /// the CPU: what the camera orbits; None without relief or before its tiles
    pub(crate) fn relief_at(&self, m: DVec2) -> Option<f64> {
        self.map_view.layered.map.relief_at(m)
    }

    /// The relief's altitude the camera asks of the engine (`isard_map::ground::ReliefAltitude`)
    pub(crate) fn ground_view(&self) -> isard_map::ground::Exaggerated<'_> {
        ground!(self)
    }
}

/// The exports taking the host's loaders (`host::TileLoader`): the page's functions in a browser, the application's
/// natively, where the methods are plain Rust
#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
impl Engine {
    /// `map.setTerrain`: the relief under the raster layers from its JSON (`true`, a model's name, or the JSON of
    /// `isard_layers::relief::presets::TerrainOptions`, its exaggeration with it); `undefined` turns it off.
    /// `loaders`: the application's loaders that read some of its sources, `file_grids`: what reads the grid of each of its
    /// COGs and `GeoPackage`s (`host::SourceGrid`), both by the index its options give them. Its
    /// credits returned (`isard_layers::relief::layer::set_terrain`)
    ///
    /// # Errors
    ///
    /// Not the JSON of a relief, or a relief that cannot be (`presets::resolve`)
    #[cfg_attr(target_arch = "wasm32", wasm_bindgen(js_name = setTerrain))]
    #[expect(clippy::needless_pass_by_value, reason = "wasm-bindgen takes its strings by value")]
    pub fn set_terrain(
        &mut self,
        terrain: Option<String>,
        loaders: Vec<crate::host::TileLoader>,
        file_grids: Vec<crate::host::SourceGrid>,
    ) -> Result<Vec<String>, crate::host::Error> {
        use isard_layers::xyz::host::GivesGrid;

        // A COG's grid is its file's, read with its first tile
        let file_grids = file_grids
            .into_iter()
            .filter_map(|cog| match cog.grid() {
                Some(isard_layers::xyz::grid::GridSource::File(file)) => Some(file),
                _ => None,
            })
            .collect();
        let credits = isard_layers::relief::layer::set_terrain(
            &mut self.map_view.layered.map,
            &*self.shared.memory,
            terrain.as_deref(),
            loaders,
            file_grids,
            self.map_view.redraw.clone(),
        )?;

        // Its PNG tiles decoded into pixels, those of its files read, by the map's page
        #[cfg(target_arch = "wasm32")]
        if let Some((source, _)) = &mut self.map_view.layered.map.terrain {
            source.set_decoders(self.decoders.clone());
            source.tell_failures(0, self.map_view.failures.clone());
        }
        (self.map_view.redraw)();

        Ok(credits)
    }
}
