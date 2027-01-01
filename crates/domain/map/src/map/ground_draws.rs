//! The ground's draws of a frame, over the relief or flat: consecutive raster layers composed in one draw, the pages the
//! layers over them draw into (a vector style's fills and lines), the relief alone where no raster layer covers it. The
//! frame (`isard_layers::layered_map::frame`) goes through the layers in their order and calls a method here each time
//! the ground is to be drawn; each adds its `Step`s to the frame's (`LayerWalk`).
//!
//! The pages themselves are the technique's (`isard_graphic_engine::renderer::ground_pages`).

use super::Map;
use super::layer::Layer;
use super::layers::Layers;
use super::masks::{data_masked, is_draped, raster_mut};
use super::update::FrameInputs;
use crate::camera::tiles::TileId;
use crate::ground::tiles::ground_view;
use crate::ground::{Raster, Relief};
use isard_graphic_engine::renderer::draw::DrawList;
use isard_graphic_engine::renderer::ground::tiles_drawn;
use isard_graphic_engine::renderer::ground_pages::PageContent;
use isard_graphic_engine::renderer::pages::{SourcePages, Tile};

/// Where the ground's pages are composed for the layers drawing into them (`Layer::page_content`)
#[derive(Clone, Copy)]
pub(super) struct PagesAt {
    /// The camera's zoom
    pub zoom: f64,
    /// The camera's bearing
    pub bearing: f64,
    /// Over a relief, rather than flat ground
    pub over_relief: bool,
}

/// A step of a frame's draw, in the layers' order: a group of raster layers (or the relief alone), by its draw in the
/// map's ground; a layer, by its place among the layers
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// A group of raster layers (or the ground alone), by its draw in the map's ground (`Ground::list`)
    Rasters(usize),
    /// A layer, by its place in the layers
    Layer(usize),
}

/// Where a frame is on its way through the layers, from the bottom up. `isard-layers` alone goes this way
/// (`layered_map::frame`, `prepare_layers`), in this order, as each step reads what the former ones drew:
/// `draw_polygon_mask`, `Map::draw_cut_rasters`, `Map::draw_first_ground`, then for each layer `Map::draw_raster_run`, or
/// `Map::draw_layer_pages` and `Map::layer_given_its_pages`
pub struct LayerWalk {
    /// The steps to draw so far
    pub steps: Vec<Step>,
    /// Whether tiles are still loading
    pub loading: bool,
    /// Where the ground's pages are composed
    pub(super) at: PagesAt,
    /// The ground is drawn even with no raster layer: there is a relief, or a layer draws on the ground's tiles
    needs_ground: bool,
    /// The raster layers cut by a mask of data and draped on a 3D layer (`Map::draw_cut_rasters`)
    cut_rasters: Vec<(u32, Option<usize>)>,
    /// The layers before this index have their pages in the ground (`page_content_run`)
    paged_to: usize,
    /// Whether the ground drew those pages
    paged: bool,
}

impl<L: Layer + ?Sized, R: Relief + 'static> Map<L, R> {
    /// The start of a frame's way through `layers`: nothing drawn yet, tiles still `loading` or not
    #[must_use]
    pub fn start_walk(&self, layers: &Layers<Box<L>>, loading: bool) -> LayerWalk {
        let over_relief = self.terrain.is_some();

        LayerWalk {
            steps: Vec::new(),
            loading,
            at: PagesAt {
                zoom: self.nav.camera.zoom,
                bearing: self.nav.camera.bearing,
                over_relief,
            },
            needs_ground: over_relief || layers.iter().any(|(_, layer)| layer.draws_on_ground()),
            cut_rasters: Vec::new(),
            paged_to: 0,
            paged: false,
        }
    }

    /// Draws the ground under the layers from `first` on when no raster layer draws it first: the relief is under
    /// everything, and the layers on the ground draw its tiles again. A vector style with no raster layer under it
    /// draws into its pages, on flat ground as over the relief
    pub fn draw_first_ground(
        &mut self,
        layers: &Layers<Box<L>>,
        first: usize,
        inputs: &FrameInputs<'_>,
        columns: impl Fn(u32) -> [f32; 2] + Copy,
        walk: &mut LayerWalk,
    ) {
        let run = page_content_run(layers, first, walk.at, None, columns);

        walk.paged_to = run.as_ref().map_or(0, |run| run.end);
        if !(walk.needs_ground || run.is_some()) || first_rasters_on_ground(&layers[first..]) {
            return;
        }

        // Their pages are the ground's own draw when they show as the ground does (opaque, on the whole canvas): else
        // the ground alone first, their pages over it
        let whole = run.as_ref().is_some_and(|run| run.page_content.whole());

        if !whole && walk.needs_ground {
            walk.steps.push(Step::Rasters(self.draw_ground_alone(inputs)));
        }
        if let Some(run) = &run {
            walk.paged = self.draw_page_content(inputs, &run.page_content, &mut walk.steps);
        }
        // No page: the ground alone all the same
        if whole && !walk.paged {
            walk.steps.push(Step::Rasters(self.draw_ground_alone(inputs)));
        }
    }

    /// Draws what layer `index`, which is no raster layer, draws into the ground's pages, with the layers after it that
    /// share them. Nothing when it draws into none, or when they are drawn already
    pub fn draw_layer_pages(
        &mut self,
        layers: &Layers<Box<L>>,
        index: usize,
        inputs: &FrameInputs<'_>,
        columns: impl Fn(u32) -> [f32; 2] + Copy,
        walk: &mut LayerWalk,
    ) {
        // A layer drawing into the ground's pages past those of the layers before it (a layer drawn into the frame in
        // between, another opacity, another side of a swipe): pages of its own, over what is drawn so far
        if index >= walk.paged_to
            && let Some(run) = page_content_run(layers, index, walk.at, None, columns)
        {
            walk.paged = self.draw_page_content(inputs, &run.page_content, &mut walk.steps);
            walk.paged_to = run.end;
        }
    }

    /// Gives layer `index` of `layers` the ground's pages it draws into (none when it draws into none: it forgets those
    /// of the former view), and returns it with the pages of the raster layer draped on it; None for a raster layer
    pub fn layer_given_its_pages<'a>(
        &'a self,
        layers: &'a mut Layers<Box<L>>,
        index: usize,
        walk: &LayerWalk,
    ) -> Option<(&'a mut L, Option<SourcePages<'a>>)> {
        let (layer, drape) = layer_and_draped_raster(layers, index)?;

        layer.take_pages(
            self.ground
                .vector_pages()
                .filter(|_| walk.paged && index < walk.paged_to),
        );

        // Cut by a mask of data: its pages, none where the GPU makes none, else its own tiles
        let drape = drape.and_then(
            |(id, source)| match walk.cut_rasters.iter().find(|&&(cut, _)| cut == id) {
                Some(&(_, draw)) => Some(SourcePages {
                    pool: self.ground.pages(draw?)?.pool(),
                    ..source.pages()
                }),
                None => Some(source.pages()),
            },
        );

        Some((layer, drape))
    }

    /// Draws the consecutive raster layers from `start` on, a draw of the ground for those shown in the same columns:
    /// the index past them
    pub fn draw_raster_run(
        &mut self,
        layers: &mut Layers<Box<L>>,
        start: usize,
        inputs: &FrameInputs<'_>,
        columns: impl Fn(u32) -> [f32; 2] + Copy,
        walk: &mut LayerWalk,
    ) -> usize {
        let end = layers[start..]
            .iter()
            .position(|(_, layer)| layer.ground_source().is_none())
            .map_or(layers.len(), |count| start + count);
        // What the layers after them draw into their pages (a vector style's fills and lines), those shown as the last
        // of them on the ground is (its columns of the canvas)
        let under = columns_under(&layers[start..end], columns);
        let run = page_content_run(layers, end, walk.at, under, columns);
        let page_content = run.as_ref().map(|run| &run.page_content);
        let rasters = layers.iter_mut().skip(start).take(end - start).map(|(_, layer)| layer);
        let draws = self.draw_rasters(rasters, inputs, page_content);

        walk.paged = !draws.is_empty();
        // No raster layer of theirs on the ground: the pages of the layers after them alone
        if let (true, Some(page_content)) = (draws.is_empty(), page_content) {
            walk.paged = self.draw_page_content(inputs, page_content, &mut walk.steps);
        } else if draws.is_empty() && walk.needs_ground && self.ground.ground_drawn().is_none() {
            // First on the ground and nothing of them to show (their tiles missing): the relief's ground alone, as when
            // no raster layer draws it first
            walk.steps.push(Step::Rasters(self.draw_ground_alone(inputs)));
        }
        walk.steps.extend(draws.into_iter().map(Step::Rasters));
        walk.paged_to = run.map_or(end, |run| run.end);

        end
    }

    /// Records the relief's draws over the tiles `around` the viewshed's observers and the projectors, drawn in the
    /// observers' cubes and the projectors' depths alone
    pub fn draw_relief_around(&mut self, inputs: &FrameInputs<'_>, around: &[TileId]) {
        if around.is_empty() {
            return;
        }

        let clock = self.clock(inputs.frame.now);

        if let Some((terrain, exaggeration)) = &mut self.terrain {
            crate::ground::tiles::draw_around(
                &mut self.ground,
                inputs.frame.view,
                around,
                (terrain, *exaggeration),
                clock,
            );
        }
    }

    /// Records the relief's ground alone over its own tiles (`Ground::draw_ground`: its depth, its color left as it
    /// is): its index
    fn draw_ground_alone(&mut self, inputs: &FrameInputs<'_>) -> usize {
        let clock = self.clock(inputs.frame.now);
        let tiles = self.ground_tiles.update(inputs.frame.view, inputs.loading.relief_tops);
        let terrain = self.terrain.as_mut().map(|(source, e)| (source, *e));

        self.ground
            .draw_ground(&ground_view(inputs.frame.view), tiles, terrain, clock)
    }

    /// Records the ground's draw over its own tiles with the pages of what the layers draw into them (`page_content`), no
    /// raster layer under them, flat or over the relief, the next of `steps`; false when there is no tile to draw or no
    /// page
    fn draw_page_content(
        &mut self,
        inputs: &FrameInputs<'_>,
        page_content: &PageContent,
        steps: &mut Vec<Step>,
    ) -> bool {
        let clock = self.clock(inputs.frame.now);
        let tiles = self.ground_tiles.update(inputs.frame.view, inputs.loading.relief_tops);
        let terrain = self.terrain.as_mut().map(|(source, e)| (source, *e));
        let draw = self.ground.draw(
            inputs.frame.gpu,
            &ground_view(inputs.frame.view),
            &mut [],
            terrain,
            clock,
            inputs.fog,
            Some((page_content, tiles)),
        );

        steps.extend(draw.map(Step::Rasters));

        draw.is_some()
    }

    /// The relief round the viewshed's observers and the projectors as one list (`Ground::relief_list(true)`, the
    /// draws the frame recorded round `around`'s tiles and the frame's tiles kept there), drawn into the
    /// observers' and the projectors' depths in place of the camera's; none on flat ground, or while no depth is drawn
    /// from a point (`observing`: no viewshed's observer, no projector throwing an image)
    #[must_use]
    pub fn observed_relief(&self, observing: bool) -> Option<DrawList> {
        (observing && self.terrain.is_some()).then(|| self.ground.relief_list(true))
    }

    /// Records the pages of each raster layer cut by a mask of data and draped on a 3D layer (`Ground::draw_cut`),
    /// their steps before any layer's
    pub fn draw_cut_rasters(&mut self, layers: &mut Layers<Box<L>>, inputs: &FrameInputs<'_>, walk: &mut LayerWalk) {
        let clock = self.clock(inputs.frame.now);
        let ids: Vec<u32> = data_masked(layers)
            .into_iter()
            .map(|(id, _)| id)
            .filter(|&id| is_draped(layers, id))
            .collect();

        for id in ids {
            let Some(raster) = raster_mut(layers, id) else {
                continue;
            };
            let draw = self.ground.draw_cut(inputs.frame.gpu, raster, clock);

            walk.steps.extend(draw.map(Step::Rasters));
            walk.cut_rasters.push((id, draw));
        }
    }

    /// The tiles of the ground raster layer `i` of `layers` is drawn over in this frame, with the consecutive raster
    /// layers shown in the same columns (`draw_rasters`), prepared already
    pub(super) fn tiles_under(
        &mut self,
        layers: &Layers<Box<L>>,
        i: usize,
        inputs: &FrameInputs<'_>,
        at: PagesAt,
        columns: impl Fn(u32) -> [f32; 2] + Copy,
    ) -> Vec<Tile> {
        let is_layer = |(_, layer): &(u32, Box<L>)| layer.ground_source().is_none();
        let start = layers[..i].iter().rposition(is_layer).map_or(0, |k| k + 1);
        let end = layers[i..].iter().position(is_layer).map_or(layers.len(), |k| i + k);
        let stack: Vec<(u32, &dyn Raster)> = layers[start..end]
            .iter()
            .filter_map(|(id, layer)| Some((*id, layer.ground_source().filter(|source| source.on_ground())?)))
            .collect();
        let under = columns_under(&layers[start..end], columns);
        let page_content = page_content_run(layers, end, at, under, columns).is_some();
        let own: &[Tile] = if page_content && shows_deepest(stack.iter().map(|&(_, source)| source)) {
            self.ground_tiles.update(inputs.frame.view, inputs.loading.relief_tops)
        } else {
            &[]
        };
        let groups: Vec<_> = stack
            .chunk_by(|(_, a), (_, b)| same_columns(a.look().clip, b.look().clip))
            .collect();
        let last = groups.len().saturating_sub(1);
        let Some((g, group)) = groups
            .iter()
            .enumerate()
            .find(|(_, group)| group.iter().any(|&(id, _)| id == layers[i].0))
        else {
            return Vec::new();
        };
        let sources: Vec<_> = group
            .iter()
            .map(|&(_, source)| (source.max_z(), source.tiles()))
            .collect();

        tiles_drawn(&sources, if g == last { own } else { &[] }).map_or_else(Vec::new, |(_, tiles)| tiles.to_vec())
    }

    /// Records the draws of consecutive raster layers `rasters`, prepared already, over the relief: one
    /// for each group shown in the same columns of the canvas (a swipe's sides). Those off the ground are drawn by no
    /// pass
    fn draw_rasters<'a>(
        &mut self,
        rasters: impl Iterator<Item = &'a mut Box<L>>,
        inputs: &FrameInputs<'_>,
        page_content: Option<&PageContent>,
    ) -> Vec<usize>
    where
        L: 'a,
    {
        let (mut stack, off): (Vec<&mut dyn Raster>, Vec<_>) = rasters
            .filter_map(|layer| layer.ground_source_mut())
            .partition(|source| source.on_ground());

        for source in &off {
            source.finish();
        }
        if stack.is_empty() {
            return Vec::new();
        }

        let clock = self.clock(inputs.frame.now);
        let fog = inputs.fog;
        // The relief as the raster layers are held: one draw of the ground reads both
        let mut terrain = self
            .terrain
            .as_mut()
            .map(|(source, exaggeration)| (source as &mut dyn Raster, *exaggeration));
        let view = ground_view(inputs.frame.view);
        let mut draws = Vec::new();

        // Under what layers draw into the pages, the ground's own tiles where every source stops short of the view's
        // level (`Ground::draw`): walked only when the finest source shows its deepest level
        let own: &[_] = if page_content.is_some() && shows_deepest(stack.iter().map(|source| &**source)) {
            self.ground_tiles.update(inputs.frame.view, inputs.loading.relief_tops)
        } else {
            &[]
        };
        let mut groups: Vec<_> = stack
            .chunk_by_mut(|a, b| same_columns(a.look().clip, b.look().clip))
            .collect();
        let last = groups.len() - 1;

        for (g, group) in groups.iter_mut().enumerate() {
            let terrain = terrain
                .as_mut()
                .map(|(source, exaggeration)| (&mut **source, *exaggeration));
            // The layers after the rasters draw into the pages of the last group, the one under them
            let page_content = page_content
                .filter(|_| g == last)
                .map(|page_content| (page_content, own));

            draws.extend(
                self.ground
                    .draw(inputs.frame.gpu, &view, group, terrain, clock, fog, page_content),
            );
        }
        drop(groups);
        for source in &stack {
            source.finish();
        }

        draws
    }
}

/// Whether the finest of raster sources `stack` shows its deepest level: it may stop short of the view's
fn shows_deepest<'a>(stack: impl Iterator<Item = &'a dyn Raster>) -> bool {
    stack
        .filter(|source| !source.tiles().is_empty())
        .max_by_key(|source| source.max_z())
        .is_some_and(|source| source.tiles().iter().any(|tile| tile.0 >= source.max_z()))
}

/// The columns of the canvas the last of raster layers `rasters` on the ground shows in: what the layers after them
/// draw into their pages shows there
fn columns_under<L: Layer + ?Sized>(rasters: &[(u32, Box<L>)], columns: impl Fn(u32) -> [f32; 2]) -> Option<[f32; 2]> {
    rasters.iter().rev().find_map(|(id, layer)| {
        layer
            .ground_source()
            .is_some_and(Raster::on_ground)
            .then(|| columns(*id))
    })
}

/// Whether two layers show in the same columns of the canvas (the same side of a swipe, or all of it): one
/// draw of the ground then
fn same_columns(a: [f32; 2], b: [f32; 2]) -> bool {
    a.map(f32::to_bits) == b.map(f32::to_bits)
}

/// Whether the first layers are raster layers of which one draws on the ground: the ground is then drawn by them,
/// not alone first
fn first_rasters_on_ground<L: Layer + ?Sized>(layers: &[(u32, Box<L>)]) -> bool {
    layers
        .iter()
        .map_while(|(_, layer)| Some(layer.ground_source()?.on_ground()))
        .any(|ground| ground)
}

/// Consecutive layers drawing into the same pages of the ground: what they draw there as one, and the index past the
/// last of them
struct Run {
    page_content: PageContent,
    end: usize,
}

/// The layers from `from` on that draw into the same pages of the ground, composed `at` this zoom, as one;
/// none when the first of them draws into none. The run ends at the next raster layer, at a layer drawn into the frame
/// (the layers after it are over it: pages of their own, drawn after it) and at a layer shown otherwise (`columns`: its
/// columns of the canvas by its id; an opacity of its own is the ground's draw's, so such a layer is alone in its
/// pages). The labels (`above_shadows`) are over the pages and end no run. `under`: the columns of the raster layers
/// whose pages the run draws into; a first layer shown otherwise draws into none of them
fn page_content_run<L: Layer + ?Sized>(
    layers: &[(u32, Box<L>)],
    from: usize,
    at: PagesAt,
    under: Option<[f32; 2]>,
    columns: impl Fn(u32) -> [f32; 2],
) -> Option<Run> {
    let mut run: Option<Run> = None;

    for (i, (id, layer)) in layers.iter().enumerate().skip(from) {
        if layer.ground_source().is_some() {
            break;
        }
        let Some(page_content) = layer.page_content(at.zoom, at.bearing, at.over_relief) else {
            if layer.above_shadows() {
                continue;
            }

            break;
        };
        let clip = columns(*id);

        match &mut run {
            None => {
                if under.is_some_and(|under| page_content.opacity < 1.0 || !same_columns(clip, under)) {
                    break;
                }
                run = Some(Run {
                    page_content: PageContent { clip, ..page_content },
                    end: i + 1,
                });
            }
            Some(run) => {
                if run.page_content.opacity < 1.0
                    || page_content.opacity < 1.0
                    || !same_columns(clip, run.page_content.clip)
                {
                    break;
                }
                run.page_content.pieces.extend(page_content.pieces);
                // The rotation makes the order of the layers count
                run.page_content.state = run.page_content.state.rotate_left(1) ^ page_content.state;
                run.end = i + 1;
            }
        }
    }

    run
}

/// A layer, and the raster layer draped on it with its id
type LayerAndRaster<'a, L> = (&'a mut L, Option<(u32, &'a dyn Raster)>);

/// Layer `index` of `layers` (None for a raster layer) and the raster layer draped on it (`Layer::drape`) with its id,
/// when that one is shown: hidden, it is off the 3D layers as it is off the ground
fn layer_and_draped_raster<L: Layer + ?Sized>(
    layers: &mut Layers<Box<L>>,
    index: usize,
) -> Option<LayerAndRaster<'_, L>> {
    let (layer, mut others) = layers.split_mut(index)?;

    if layer.ground_source().is_some() {
        return None;
    }

    let drape = layer
        .drape()
        .and_then(|raster| others.find_map(|(id, other)| Some((id, other.ground_source().filter(|_| id == raster)?))));

    Some((layer.as_mut(), drape))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::View;
    use crate::ground::kept::KeptAltitudes;
    use crate::map::layer::FrameScene;
    use crate::map::update::FrameLoading;
    use isard_graphic_engine::renderer::frame::LayerFrame;
    use isard_graphic_engine::renderer::graph::Layering;
    use isard_graphic_engine::renderer::ground_pages::NO_COLUMNS;

    /// Pages at zoom 10, north up, on flat ground
    const AT: PagesAt = PagesAt {
        zoom: 10.0,
        bearing: 0.0,
        over_relief: false,
    };

    /// The whole canvas
    const UNCLIPPED: [f32; 2] = NO_COLUMNS;

    /// A layer drawing into the ground's pages at an opacity as a whole, or into the frame (none), or labels
    #[derive(Default)]
    struct Paged {
        paged: Option<f32>,
        /// Labels: over the shadows
        labels: bool,
    }

    impl Layer for Paged {
        fn update(&mut self, _frame: &LayerFrame<'_, View, KeptAltitudes>, _loading: &FrameLoading<'_>) -> bool {
            false
        }

        fn lists<'a>(&'a self, _scene: &mut FrameScene<'a>, _layering: Layering) {}

        fn page_content(&self, _zoom: f64, _bearing: f64, _relief: bool) -> Option<PageContent> {
            self.paged.map(|opacity| PageContent {
                opacity,
                ..PageContent::default()
            })
        }

        fn above_shadows(&self) -> bool {
            self.labels
        }
    }

    /// A stack of layers: each drawing into the ground's pages at an opacity, or into the frame (none)
    fn stack(paged: &[Option<f32>]) -> Layers<Box<Paged>> {
        let mut layers = Layers::default();

        for &paged in paged {
            layers.add(Box::new(Paged {
                paged,
                ..Paged::default()
            }));
        }
        layers
    }

    /// The end of the run of `layers` from `from`, each layer in `columns` by its place in the stack
    fn run_end(
        layers: &Layers<Box<Paged>>,
        from: usize,
        under: Option<[f32; 2]>,
        columns: &[[f32; 2]],
    ) -> Option<usize> {
        let place = |id: u32| layers.iter().position(|(i, _)| *i == id).unwrap_or(0);

        page_content_run(layers, from, AT, under, |id| columns[place(id)]).map(|run| run.end)
    }

    #[test]
    fn a_layer_drawn_into_the_frame_ends_the_run_of_the_pages() {
        // A vector layer, circles drawn into the frame, a vector layer: the second is over the circles, in pages of
        // its own
        let layers = stack(&[Some(1.0), None, Some(1.0)]);
        let all = [UNCLIPPED; 3];

        assert_eq!(run_end(&layers, 0, None, &all), Some(1));
        assert_eq!(run_end(&layers, 1, None, &all), None);
        assert_eq!(run_end(&layers, 2, None, &all), Some(3));
        // Two vector layers in a row share their pages
        assert_eq!(run_end(&stack(&[Some(1.0), Some(1.0)]), 0, None, &all), Some(2));
    }

    #[test]
    fn the_labels_end_no_run() {
        let mut layers = stack(&[Some(1.0)]);

        layers.add(Box::new(Paged {
            labels: true,
            ..Paged::default()
        }));
        layers.add(Box::new(Paged {
            paged: Some(1.0),
            ..Paged::default()
        }));

        assert_eq!(run_end(&layers, 0, None, &[UNCLIPPED; 3]), Some(3));
    }

    #[test]
    fn a_layer_on_another_side_of_the_swipe_has_pages_of_its_own() {
        let layers = stack(&[Some(1.0), Some(1.0)]);
        let left = [0.0, 300.0];

        // The second on the left of the swipe alone: not in the first's pages
        assert_eq!(run_end(&layers, 0, None, &[UNCLIPPED, left]), Some(1));
        assert_eq!(run_end(&layers, 1, None, &[UNCLIPPED, left]), Some(2));
        // Over raster layers on the whole canvas, a layer on the left draws into none of their pages; one shown as
        // they are does
        assert_eq!(run_end(&layers, 0, Some(UNCLIPPED), &[left, left]), None);
        assert_eq!(run_end(&layers, 0, Some(left), &[left, left]), Some(2));

        let run = page_content_run(&layers, 0, AT, None, |_| left).map(|run| run.page_content.clip);

        assert_eq!(run, Some(left));
    }

    #[test]
    fn a_translucent_layer_is_alone_in_its_pages() {
        let all = [UNCLIPPED; 3];
        let layers = stack(&[Some(1.0), Some(0.5), Some(1.0)]);

        assert_eq!(run_end(&layers, 0, None, &all), Some(1));
        assert_eq!(run_end(&layers, 1, None, &all), Some(2));
        // Its opacity is its ground's draw's, not the raster layers' under it
        assert_eq!(run_end(&layers, 1, Some(UNCLIPPED), &all), None);

        let opacity = page_content_run(&layers, 1, AT, None, |_| UNCLIPPED).map(|run| run.page_content.opacity);

        assert_eq!(opacity, Some(0.5));
    }
}
