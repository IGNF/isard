//! The task that prepares a vector tile for the engine, in one call: the tile read (`mvt`, from its tile of the
//! source's deepest level past it), its features styled (`styles`), cut to the tile (`cut`) and made ready for the GPU
//! (`mesh`). The basemap workers run it (`bindings/vector-tiles`), the native application on its threads: the frame's
//! thread only uploads what comes out.

use super::cut::{CutTile, cut_tile};
use super::mesh::{TileFills, TileLines, TileMesh, tessellate, tile_corners};
use super::mvt::{self, TileLayer};
use super::styles::{self, StyledTile, TileAt};
use crate::city::RoofMode;
use crate::city::extrusion::Roofs;
use crate::maplibre_style::{Drawn, Style};
use isard_graphic_engine::scene::points;
use isard_graphic_engine::scene::polylines::Polylines;
use isard_graphic_engine::scene::shapes::Polygons;

/// A tile prepared for the engine: its features styled, cut, and made ready for the GPU
#[derive(Debug, Default, PartialEq)]
pub struct PreparedTile {
    /// The styles of its features and what each is, in the order they are drawn
    pub styled: StyledTile,
    /// The names of the tile's layers read, which the features' sources number
    pub layer_names: Vec<String>,
    /// Its features cut to the tile, in the same order
    pub cut: CutTile,
    /// Its fills, lines and buildings ready for the GPU
    pub mesh: TileMesh,
}

/// Per layer of `style`, whether its polygons are raised into buildings (`fill-extrusion`)
fn raised(style: &Style) -> Vec<bool> {
    style.layers.iter().map(|l| l.drawn == Some(Drawn::Extrusion)).collect()
}

/// The tile `at` prepared from `bytes` (its tile of the source's deepest level past it; none: its backgrounds alone)
/// under `style`, its buildings' roofs made by `roofs`, its fills with their prisms over the relief if `prism`
///
/// # Errors
///
/// The tile is malformed (`mvt::Error`)
pub fn prepare(
    style: &Style,
    bytes: &[u8],
    at: TileAt,
    roofs: RoofMode,
    prism: bool,
) -> Result<PreparedTile, mvt::Error> {
    let layers = mvt::decode(bytes, styles::source_layers(style))?;

    Ok(prepare_decoded(style, layers, at, roofs, prism))
}

/// The tile `at` prepared from its decoded `layers` (`prepare`), which may hold more layers than `style` reads (those
/// its labels read)
#[must_use]
pub fn prepare_decoded(
    style: &Style,
    layers: Vec<TileLayer>,
    at: TileAt,
    roofs: RoofMode,
    prism: bool,
) -> PreparedTile {
    let styled = styles::style_tile(style, &layers, at);
    let cut = cut_tile(&styled.features, &layers, &at, roofs, style.layers.len());
    let mesh = mesh_of(&cut, &raised(style), prism);

    PreparedTile {
        styled,
        layer_names: layers.into_iter().map(|l| l.name).collect(),
        cut,
        mesh,
    }
}

/// A cut tile made ready for the GPU (`mesh::tessellate`): the polygons of the `raised` sublayers extruded
fn mesh_of(cut: &CutTile, raised: &[bool], prism: bool) -> TileMesh {
    let (fills, lines) = (&cut.fills, &cut.lines);
    let polygon_points = points(&fills.points);
    let outlines = points(&fills.roof_outlines);
    let fills = TileFills {
        polygons: Polygons {
            points: &polygon_points,
            ring_start: &fills.ring_start,
            polygon_start: &fills.polygon_start,
        },
        feature: &fills.feature,
        start: &fills.fill_start,
        raised,
        tile: Some(tile_corners(cut.tile)),
        roofs: Roofs {
            shapes: &fills.roofs,
            heights: &fills.roof_heights,
            outlines: &outlines,
            outline_start: &fills.roof_outline_start,
            metres: fills.roof_metres,
        },
    };
    let lines = TileLines {
        lines: Polylines {
            points: &lines.points,
            start: &lines.start,
            feature: &lines.feature,
        },
        start: &lines.line_start,
    };

    tessellate(&fills, &lines, prism)
}
