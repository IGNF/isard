//! The tiles the ground is drawn over where no raster layer gives them (the relief's ground alone, under the layers
//! drawn on the ground): the tiles a raster source would draw, streamed by the view as the rasters' are
//! (`isard_graphic_engine::streaming` over an `XyzSource` with no content: nothing is loaded, only the tiles wanted,
//! their level held near a threshold by the streaming's hysteresis); and the tiles of the relief round a viewshed's
//! observers left to draw where the frame's relief does not cover them (`draw_around`). The renderer draws them
//! (`isard_graphic_engine::renderer::ground`); MapLibre draws its terrain on its render source's covering tiles too.

use super::pyramid::{RASTER_PIXELS, XyzSource};
use crate::camera::View;
use crate::camera::tiles::key_tile;
use crate::camera::tiles::{ReliefTops, StreamedTiles, TileId, TileMeasure};
use glam::{DMat4, DVec2, DVec3};
use isard_geodesy::projection::Projection;
use isard_graphic_engine::renderer::ground::{Clock, Ground, GroundSource, GroundView};
use isard_graphic_engine::renderer::pages::Tile;
use isard_graphic_engine::streaming::{Motion, Streaming};
use std::collections::HashSet;

/// The deepest tiles of the ground drawn alone: as a raster layer's, past which the tiles only grow smaller than the
/// relief's own detail
pub const GROUND_MAX_LEVEL: u8 = 20;
/// Levels a tile of the relief round a viewshed's observers is split at most where the frame's relief covers part of it
const AROUND_SPLITS: u8 = 3;

/// How the renderer's ground places its tiles in `view` (`GroundView`): its center and scale, its tiles' edges curved
/// on the globe and on a projected plane
#[must_use]
pub fn ground_view(view: &View) -> GroundView {
    GroundView {
        center: view.center,
        world_size: view.world_size,
        curved: view.globe.factor > 0.0 || view.plane.is_some(),
    }
}

/// The tiles of the ground drawn alone, kept from frame to frame: the tree the view streams, the view and the relief's
/// tops its last traversal saw
pub struct GroundTiles {
    source: XyzSource,
    stream: Streaming<()>,
    /// The view and the relief's tops of the last traversal: the next one runs only if either changed
    seen: Option<(ViewKey, ReliefTops)>,
    tiles: Vec<Tile>,
}

/// What the tiles in view depend on: the view's matrix, center and scale (a pan or a zoom about the center may keep the
/// matrix of the local frame), its pixels per metre of altitude, and its projection (two UTM zones seen from the same
/// camera have the same numbers)
type ViewKey = (DMat4, DVec2, [f64; 2], Option<Projection>);

impl Default for GroundTiles {
    fn default() -> Self {
        Self {
            // No level has content: the tree is only walked
            source: XyzSource {
                first_level: u8::MAX,
                deepest: GROUND_MAX_LEVEL,
                refine_pixels: RASTER_PIXELS,
            },
            // Contents never weighed nor let go: the tree holds none
            stream: Streaming::new(DVec3::ZERO, 1.0, usize::MAX),
            seen: None,
            tiles: Vec::new(),
        }
    }
}

impl GroundTiles {
    /// The tiles the ground is drawn over in `view`, lifted by the relief's `tops`, the most wanted first (the
    /// nearest to the eye)
    pub fn update(&mut self, view: &View, tops: &ReliefTops) -> &[Tile] {
        let key = (
            view.view_proj,
            view.center,
            [view.world_size, view.vertical],
            view.plane.map(|plane| plane.plane()),
        );
        let changed = self
            .seen
            .as_ref()
            .is_none_or(|(seen_key, seen_tops)| *seen_key != key || !seen_tops.is_same(tops));

        if changed {
            self.seen = Some((key, tops.clone()));

            let measure = StreamedTiles {
                measure: TileMeasure::new(view, tops, f64::INFINITY),
                key_tile,
                refine_pixels: self.source.refine_pixels,
                first_level: 0,
            };

            self.stream.update(&self.source, &measure, Motion::ARRIVED, 0.0);
            self.tiles.clear();
            self.tiles.extend(
                self.stream
                    .wanted()
                    .iter()
                    .map(|&node| key_tile(self.stream.tree().key(node))),
            );
        }

        &self.tiles
    }
}

/// Records the relief round a viewshed's observers (`tiles`, `isard_analysis::visibility::viewshed::relief_tiles`) into
/// `ground` for their cubes alone: the frame's relief kept there where it is as fine, the rest drawn from these tiles
/// (off the view, or finer near the observers: `uncovered`)
pub fn draw_around<S: GroundSource>(
    ground: &mut Ground,
    view: &View,
    tiles: &[TileId],
    terrain: (&mut S, f32),
    clock: Clock,
) {
    // The frame's tiles with finer ones of these inside them: left out of the cubes
    let inside = ancestors(tiles);
    let refined = |&(z, x, y): &Tile| inside.contains(&TileId::new(z, x, y));

    ground.keep_around(refined);

    let kept: HashSet<TileId> = ground
        .drawn()
        .iter()
        .filter(|t| !refined(t))
        .map(|&(z, x, y)| TileId::new(z, x, y))
        .collect();
    let rest: Vec<Tile> = uncovered(tiles, &kept, AROUND_SPLITS)
        .into_iter()
        .map(|t| (t.z, t.x, t.y))
        .collect();

    ground.draw_around(&ground_view(view), &rest, terrain, clock);
}

/// Every ancestor of `tiles`: a tile among them has some of them inside it
fn ancestors<'a>(tiles: impl IntoIterator<Item = &'a TileId>) -> HashSet<TileId> {
    tiles
        .into_iter()
        .flat_map(|&t| std::iter::successors(t.parent(), |p| p.parent()))
        .collect()
}

/// Of `tiles`, what `drawn` (tiles that do not overlap) leaves uncovered: a tile with a drawn ancestor (or itself
/// drawn) left out, one with drawn tiles inside it split into its children, `depth` levels at most (kept whole past
/// them, over what is drawn there), one with none kept
fn uncovered(tiles: &[TileId], drawn: &HashSet<TileId>, depth: u8) -> Vec<TileId> {
    let inside = ancestors(drawn);
    let covered = |tile: TileId| std::iter::successors(Some(tile), |t| t.parent()).any(|t| drawn.contains(&t));
    let mut out = Vec::new();
    let mut stack: Vec<(TileId, u8)> = tiles.iter().map(|&t| (t, 0)).collect();

    while let Some((tile, level)) = stack.pop() {
        if covered(tile) {
            continue;
        }
        if inside.contains(&tile) && level < depth {
            stack.extend(tile.children().map(|c| (c, level + 1)));
        } else {
            out.push(tile);
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Camera;

    #[test]
    fn another_projection_under_a_still_camera_has_its_own_tiles() {
        // Two UTM zones at the same place: the same numbers in the view, the grid's north turned by some 16°
        let view = |epsg: u32| {
            let mut camera = Camera::new(6.0, 48.0, 9.0);

            (camera.width, camera.height) = (1600.0, 900.0);
            camera.plane = Projection::from_epsg(epsg);
            camera.view()
        };
        let tops = ReliefTops::default();
        let mut kept = GroundTiles::default();
        let before = kept.update(&view(32631), &tops).to_vec();
        let mut after = kept.update(&view(32635), &tops).to_vec();
        let mut fresh = GroundTiles::default().update(&view(32635), &tops).to_vec();

        assert_ne!(after, before);
        after.sort_unstable();
        fresh.sort_unstable();
        assert_eq!(after, fresh);
    }

    #[test]
    fn what_is_drawn_is_left_out_of_the_tiles_round_it() {
        let drawn: HashSet<TileId> = [TileId::new(3, 2, 2), TileId::new(4, 6, 6)].into_iter().collect();
        let tiles = [TileId::new(2, 1, 1), TileId::new(2, 0, 0), TileId::new(4, 4, 5)];
        let mut out = uncovered(&tiles, &drawn, 2);

        out.sort();
        // (2,1,1) holds (3,2,2) drawn and (4,6,6) inside (3,3,3): its other children, (3,3,3)'s other children;
        // (2,0,0) none drawn: whole; (4,4,5) inside (3,2,2) drawn: left out
        let mut expected = vec![
            TileId::new(2, 0, 0),
            TileId::new(3, 3, 2),
            TileId::new(3, 2, 3),
            TileId::new(4, 7, 6),
            TileId::new(4, 6, 7),
            TileId::new(4, 7, 7),
        ];

        expected.sort();
        assert_eq!(out, expected);
    }
}
