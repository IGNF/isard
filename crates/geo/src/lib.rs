//! Where things are: camera and projections, geodesy of the body (WGS 84 by default) and the French geoid, Web
//! Mercator tile selection, label placement, the geometry made ready for the GPU. No WebGL, no I/O: tested natively
//!
//! - `view`: what the camera sees: the camera and its projections, the tiles in view, the page table of a tile pool
//! - `body`: the body the map is drawn on (the Earth, the Moon, Mars) and the French geoid
//! - `mesh`: polygons, lines and vector tiles made ready for the GPU
//! - `raster`: the bookkeeping of the raster tiles: which is in which slot of a pool, what to draw and load
//! - `style`: the styles of the feature layers, as the GPU reads them
//! - `symbols`: the labels of the symbol layers, their placement and fading
//! - `collision`: label placement
//! - `flow`: the particles of the flow layers, carried by a field of velocities
//! - `models`: the instances of the model layers, as the vertex shaders read them
//! - `pick`: what a picking pass's pixels say is under a screen point
//! - `viewshed`: what can be seen from points, the observers and their cubes of depths
//! - `sight`: lines of sight, whether a point sees another
//! - `projector`: a camera's image thrown onto the scene from where it stood
//! - `panorama`: the oriented images of a street-level panorama projected onto the scene

#![forbid(unsafe_code)]

pub mod body;
pub mod collision;
pub mod flow;
pub mod mesh;
pub mod models;
pub mod panorama;
pub mod pick;
pub mod projector;
pub mod raster;
pub mod sight;
pub mod style;
pub mod symbols;
pub mod view;
pub mod viewshed;
