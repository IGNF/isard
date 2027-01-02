//! The relief as a raster layer of altitudes: made from the options `setTerrain` takes (`set_terrain`), its sources read
//! by the application's loaders and its files' grids. Only a change of exaggeration keeps the tiles of the relief in
//! place (`is_relief`).
//!
//! `ReliefLayer` is the type `RasterLayer`, so what it does each frame is read in the rasters' files:
//!
//! - its tiles' requests, arrivals and uploads: `crate::xyz::layer` (`stream`, `take_arrivals`, `upload`); the tiles
//!   chosen and kept: `crate::xyz::tiles`
//! - a tile's download: `crate::xyz::raster_download`, which asks the altitudes of `super::source::Relief` in place of
//!   an image (`AltitudeSource::altitudes`)
//! - its altitudes drawn: `isard_graphic_engine::renderer::ground`, whose vertex shader lifts the ground by them

use super::presets::TerrainOptions;
use super::source::Relief;
use super::{terrain_geoid, terrain_levels};
use crate::xyz::file_grid::FileGrid;
use crate::xyz::host::RasterHost;
use crate::xyz::layer::{RasterLayer, RasterOptions, UNCLIPPED};
use isard_graphic_engine::renderer::ground::Look;
use isard_rhi::memory::Gpu;
use std::rc::Rc;

/// The relief of a map: a raster layer of altitudes
pub type ReliefLayer<H> = RasterLayer<H, Rc<Relief<H>>>;

/// Sets the relief of `map` under its raster layers (`map.setTerrain`), from its JSON (`TerrainOptions::from_json`:
/// `true`, a model's name, the options with their exaggeration); none, or `false`, turns it off. Some of its sources
/// are read by the application's `loaders` and the grids of its files (`file_grids`), by the index its options give
/// them. When only the exaggeration changes, the relief in place keeps its tiles. `redraw` asks the host for a frame as
/// its tiles arrive. Its credits returned. The one setting of the relief, for the page's engine and the native
/// application
///
/// # Errors
///
/// Not the JSON of a relief, or a relief that cannot be (`presets::resolve`)
pub fn set_terrain<L: ?Sized, H: RasterHost>(
    map: &mut isard_map::map::Map<L, ReliefLayer<H>>,
    memory: &dyn Gpu,
    terrain: Option<&str>,
    loaders: Vec<H::TileLoader>,
    file_grids: Vec<Rc<FileGrid<H>>>,
    redraw: Rc<dyn Fn()>,
) -> Result<Vec<String>, String> {
    let given = match terrain {
        Some(json) => TerrainOptions::from_json(json).map_err(|e| format!("isard: {e}"))?,
        None => None,
    };
    let Some(mut options) = given else {
        map.terrain = None;
        return Ok(Vec::new());
    };
    // The exaggeration is the map's: the same relief more or less exaggerated keeps its tiles
    let exaggeration = options.exaggeration.take().unwrap_or(1.0).max(0.0) as f32;
    let body = map.nav.camera.body;

    match &mut map.terrain {
        Some((source, current)) if source.is_relief(&options, &body, &loaders) => *current = exaggeration,
        _ => {
            map.terrain = Some((
                ReliefLayer::from_options(memory, options, body, (loaders, file_grids), redraw)?,
                exaggeration,
            ));
        }
    }

    Ok(map
        .terrain
        .as_ref()
        .map_or_else(Vec::new, |(source, _)| source.credits().to_vec()))
}

impl<H: RasterHost> ReliefLayer<H> {
    /// The relief of `options` (their exaggeration aside: the map's) on `body`, some of its sources read by the page's
    /// `loaders` and the grids of its files; `redraw` asks its host for a frame (`RasterLayer::new`). The one making of
    /// a relief, for the page's engine and the native application (`set_terrain`)
    ///
    /// # Errors
    ///
    /// A relief that cannot be (`presets::resolve`)
    pub fn from_options(
        memory: &dyn Gpu,
        options: TerrainOptions,
        body: isard_geodesy::body::Body,
        (loaders, file_grids): (Vec<H::TileLoader>, Vec<Rc<FileGrid<H>>>),
        redraw: Rc<dyn Fn()>,
    ) -> Result<Self, String> {
        let resolved = super::presets::resolve(&options, &body).map_err(|e| format!("isard: {e}"))?;
        let (min_z, max_z) = terrain_levels(&body, Some(resolved.max_z));
        let source = Self::new(
            memory,
            RasterOptions {
                // Its tiles come from its sources (`Relief::source`), not from a template
                url: String::new(),
                min_z,
                max_z,
                ground: true,
                relief: Some(Rc::new(Relief {
                    options,
                    source: resolved.source,
                    body,
                    geoid: terrain_geoid(resolved.geoid, &body),
                    loaders,
                    file_grids,
                    credits: resolved.credits,
                })),
                body,
                size: isard_map::ground::kept::SIDE as i32,
                loader: None,
                grid: None,
                cog: None,
                blank: Rc::from([]),
            },
            Look {
                opacity: 1.0,
                saturation: 1.0,
                clip: UNCLIPPED,
            },
            redraw,
        );

        Ok(source)
    }

    /// The credits of its models, a relief's
    #[must_use]
    pub fn credits(&self) -> &[String] {
        self.options.relief.as_ref().map_or(&[], |relief| &relief.credits)
    }

    /// Whether it is the relief of these options on `body`, read with these loaders (its COGs are named by its
    /// options): only its exaggeration may change
    #[must_use]
    pub fn is_relief(
        &self,
        options: &TerrainOptions,
        body: &isard_geodesy::body::Body,
        loaders: &[H::TileLoader],
    ) -> bool {
        self.options.body == *body
            && self
                .options
                .relief
                .as_ref()
                .is_some_and(|relief| relief.options == *options && relief.loaders == loaders)
    }
}
