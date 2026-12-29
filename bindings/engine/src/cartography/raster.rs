//! The raster layers' exports (`bindings`), and the page as their host (`cartography::page`). The layer itself, its pool
//! of tiles, their stand-ins and their requests, is `isard_layers::xyz::layer`; the relief it draws on,
//! `isard_layers::relief`.

mod bindings;

/// A raster source on wgpu: the engine's (`isard_layers::xyz::layer`), its polar caps with it
pub type RasterLayer = isard_layers::xyz::layer::RasterLayer<crate::host::Platform>;

/// The raster layer `layer` is, when it is one (`isard_layers::xyz::layer::as_raster`)
pub(crate) fn as_raster(layer: &dyn isard_map::map::layer::Layer) -> Option<&RasterLayer> {
    isard_layers::xyz::layer::as_raster(layer)
}
