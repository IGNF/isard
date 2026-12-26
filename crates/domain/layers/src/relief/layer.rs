//! The relief as a raster layer of altitudes (`crate::xyz::layer::RasterLayer`): made from the options `setTerrain`
//! takes, its sources read by the application's loaders and its COGs' grids, told apart from another relief so that
//! only a change of exaggeration keeps its tiles.

use super::presets::TerrainOptions;
use super::{terrain_geoid, terrain_levels};
use crate::xyz::attempt::Relief;
use crate::xyz::file_grid::FileGrid;
use crate::xyz::host::RasterHost;
use crate::xyz::layer::{RasterLayer, RasterOptions, UNCLIPPED};
use isard_graphic_engine::renderer::ground::Look;
use isard_rhi::memory::Gpu;
use std::rc::Rc;

impl<H: RasterHost, C> RasterLayer<H, C> {
    /// The relief of `options` (their exaggeration aside: the map's) on `body`, some of its sources read by the
    /// page's `loaders`; `redraw` asks its host for a frame (`RasterLayer::new`). The one making of a relief, for the
    /// page's engine and the native application (`map::Map::set_terrain`)
    ///
    /// # Errors
    ///
    /// A relief that cannot be (`presets::resolve`)
    pub fn relief(
        memory: &dyn Gpu,
        options: TerrainOptions,
        body: isard_geodesy::body::Body,
        loaders: Rc<[H::TileLoader]>,
        cogs: Rc<[Rc<FileGrid<H>>]>,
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
                relief: Some(Relief {
                    options,
                    source: Rc::new(resolved.source),
                    loaders,
                    cogs,
                    credits: resolved.credits,
                }),
                body,
                geoid: terrain_geoid(Some(resolved.geoid), &body),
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
                .is_some_and(|relief| relief.options == *options && *relief.loaders == *loaders)
    }
}
