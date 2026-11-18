//! Where things are: camera and projections, geodesy of the body (WGS 84 by default) and the French geoid, Web
//! Mercator tile selection, label placement, the geometry made ready for the GPU. No WebGL, no I/O: tested natively
//!
//! - `view`: what the camera sees: the camera and its projections, the tiles in view, the page table of a tile pool
//! - `body`: the body the map is drawn on (the Earth, the Moon, Mars) and the French geoid
//! - `mesh`: polygons, lines and vector tiles made ready for the GPU
//! - `raster`: the bookkeeping of the raster tiles: which is in which slot of a pool, what to draw and load
//! - `style`: the styles of the feature layers, as the GPU reads them
//! - `symbols`: the labels of the symbol layers, their placement and fading (`symbols::collision`: the screen's grid)
//! - `loading`: the loading state of the tiles of the layers loaded by tree (3D Tiles, point clouds), the GPU memory
//!   budget they share
//! - `flow`: the particles of the flow layers, carried by a field of velocities
//! - `models`: the instances of the model layers, as the vertex shaders read them
//! - `pick`: what a picking pass's pixels say is under a screen point
//! - `analysis`: what can be seen from points (`viewshed`), lines of sight (`sight`)
//! - `media`: images thrown onto the scene: a camera's (`projector`), a street-level panorama's (`panorama`)
//! - `draw`: a frame's draw list, what each layer draws in which of the frame's passes (`draw::graph`), which a
//!   backend encodes
//! - `module` (feature `module`): the tessellation module, `mesh::vector_tiles` exported to the basemap workers

#![forbid(unsafe_code)]

pub mod analysis;
pub mod body;
pub mod draw;
pub mod flow;
pub mod loading;
pub mod media;
pub mod mesh;
pub mod models;
#[cfg(feature = "module")]
mod module;
pub mod pick;
pub mod raster;
pub mod style;
pub mod symbols;
pub mod view;
