//! Where things are on the screen and what the GPU gets from them: the camera and its views (the flat views placed by
//! `isard-geodesy`'s projections, the bodies its ellipsoids), Web Mercator tile selection, the geometry made ready for
//! the GPU, and each trade's computations in its own folder. No GPU, no I/O: tested natively.
//!
//! The base, which every trade uses:
//!
//! - `view`: what the camera sees: the camera and its projections, the tiles in view, anchors, the sun
//! - `loading`: the loading state of the tiles of the layers loaded by tree (3D Tiles, point clouds), the GPU memory
//!   budget they share
//! - `draw`: a frame's draw list, what each layer draws in which of the frame's passes (`draw::graph`), which a
//!   backend encodes
//! - `pick`: what a picking pass's pixels say is under a screen point
//! - `raster`: the pool of the raster tiles the ground's imagery, the relief and the draped layers share, its page
//!   tables
//! - `mesh`: polygons, lines, points and volumes made ready for the GPU
//! - `style`: the styles of the feature layers, as the GPU reads them
//!
//! The trades, one folder each (the trades and what each may use: `docs/contribute/domain.md`, checked by
//! `scripts/lint/trades.ts`):
//!
//! - `cartography`: the basemaps: the vector tiles, the labels, a raster in a projected CRS's own grid
//! - `data`: URLs resolved against their document's (the Mapbox Vector Tiles are read by `isard-layers`)
//! - `relief`: the altitudes of the elevation tiles, cleaned and raised to the ellipsoid
//! - `city`: buildings extruded with their roofs, the instances of the model layers
//! - `networks`: the network layers' style, costs and levels of detail
//! - `analysis`: what can be seen from points (`viewshed`), lines of sight (`sight`)
//! - `imagery`: images thrown onto the scene: a camera's (`projector`), a street-level panorama's (`panorama`)
//!
//! - `module` (feature `module`): the vector tiles module, the tiles' reader (`isard-layers`) and
//!   `cartography::vector_tiles` exported to the basemap workers

#![forbid(unsafe_code)]

pub mod analysis;
pub mod cartography;
pub mod city;
pub mod data;
pub mod draw;
pub mod imagery;
pub mod loading;
pub mod mesh;
#[cfg(feature = "module")]
mod module;
pub mod networks;
pub mod pick;
pub mod raster;
pub mod relief;
pub mod style;
pub mod view;
