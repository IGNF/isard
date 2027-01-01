//! The map's part of each step of a frame (`isard_layers::layered_map::frame::ViewFrame::run`), whatever its layers:
//!
//! 1. `Map::take_results`: what the layers' tasks gave is taken in;
//! 2. `Map::stream`: their tiles are selected;
//! 3. `Map::upload`: their tiles are uploaded;
//! 4. `Map::update`, for each view drawn: the raster layers are composed on the ground, the other layers list their
//!    draws in their order;
//! 5. `keep_to_budget`, after the frame: the tiles past the memory budget are unloaded, whichever layer holds them.
//!
//! Each layer is given its budgets and the camera's motion (`FrameLoading`). The budgets' numbers and rules are the
//! technique's (`isard_graphic_engine::streaming::budgets`); the map only shares them between its layers.

use super::Map;
use super::layer::Layer;
use super::layers::Layers;
use super::masks::{
    data_masked, data_masks_changed, draw_polygon_masks, hidden_masks, is_draped, load_data_masks, raster_mut,
    read_data_masks,
};
use crate::camera::View;
use crate::camera::tiles::{ReliefTops, TileId};
use crate::ground::kept::KeptAltitudes;
use crate::ground::tiles::ground_view;
use crate::ground::{Raster, Relief};
use isard_graphic_engine::renderer::frame::LayerFrame;
use isard_graphic_engine::renderer::ground::tiles_drawn;
use isard_graphic_engine::renderer::ground_pages::{NO_COLUMNS, PageContent};
use isard_graphic_engine::renderer::pages::{SourcePages, Tile};
use isard_graphic_engine::streaming::budgets::{LoadingProfile, Memory, over_budget};
use isard_rhi::memory::Gpu;

/// What a layer loading its own tiles reads at each step of a frame: the frame's number and time, the camera's
/// motion and the destination of its flight, how tiles load, what the layers' tiles hold on the GPU and their budget,
/// the relief's tops
#[derive(Clone, Copy)]
pub struct FrameLoading<'a> {
    /// The frame's number
    pub number: u64,
    /// The frame's time (ms, the host's clock)
    pub now: f64,
    /// The camera moved during the last frames
    pub moving: bool,
    /// The destination of a camera flight, from its start to its end, with its generation (another number for each
    /// destination): what a layer loads in advance, its tiles chosen once per generation
    pub flight: Option<(u64, &'a View)>,
    /// How tiles load and show
    pub loading: LoadingProfile,
    /// What the layers' tiles hold on the GPU, and their budget
    pub memory: Memory,
    /// When the frame's uploads to the GPU stop (ms, the host's clock): one time shared by every layer, each still
    /// uploading one tile past it so that none stops loading
    pub uploads_until: f64,
    /// The highest ground of the relief under each tile (`Navigation::relief_tops`); `ReliefTops::flat` without relief
    pub relief_tops: &'a ReliefTops,
}

impl FrameLoading<'_> {
    /// A layer updated on its own at `now` (ms, the host's clock), without a map's budgets (a tool or a test drawing
    /// one layer): its tiles loaded as they come, kept without limit
    #[must_use]
    pub fn alone(now: f64) -> Self {
        Self {
            number: 0,
            now,
            moving: false,
            flight: None,
            loading: LoadingProfile::IMMEDIATE,
            memory: Memory::UNLIMITED,
            uploads_until: now + LoadingProfile::IMMEDIATE.upload_budget_ms,
            relief_tops: ReliefTops::flat(),
        }
    }
}

/// Runs the steps of a frame on `layer` alone, in their order, without a map (a tool, a test): its results taken in, its
/// tiles selected and uploaded, its draws listed (`Layer::update`'s answer). Not for a point cloud: its nodes are
/// uploaded by the map's own upload step, never by the layer
pub fn update_alone(layer: &mut impl Layer, frame: &LayerFrame<'_, View, KeptAltitudes>) -> bool {
    let loading = FrameLoading::alone(frame.now);

    layer.take_results(frame.now);
    layer.stream(frame.view, &loading);
    layer.upload(frame.gpu, &loading);

    layer.update(frame, &loading)
}

/// Past their `budget` (bytes), unloads the tiles drawn least recently (never those of `frame`), whichever their
/// layer: the 3D Tiles' meshes, the point clouds' nodes, the vector tiles parked. What the layers hold after
pub fn keep_to_budget<T: Layer>(layers: &mut Layers<T>, frame: u64, budget: usize) -> usize {
    // The hidden layers too: they keep their tiles, drawn least recently
    let held = layers.all().map(|(_, layer)| layer.gpu_bytes()).sum();
    let memory = Memory { held, budget };
    let mut candidates = Vec::new();

    if held > budget {
        for (index, (_, layer)) in layers.all().enumerate() {
            layer.unloadable(frame, index, &mut candidates);
        }
    }

    let unload = over_budget(memory, candidates);
    let held = held - unload.iter().map(|(_, bytes, _)| bytes).sum::<usize>();

    for (_, _, (index, tile)) in unload {
        if let Some((_, layer)) = layers.all_mut().nth(index) {
            layer.unload(tile);
        }
    }

    held
}

/// What a frame gives the map preparing it: the frame its relief and its raster layers update in (its view, its time,
/// the GPU's memory; neither relief nor drape in it, `LayerFrame::of_view`), and what the map gives its layers
/// besides (`Map::frame_loading`)
#[derive(Clone, Copy)]
pub struct FrameInputs<'a> {
    /// The frame of the relief and the raster layers
    pub frame: &'a LayerFrame<'a, View, KeptAltitudes>,
    /// The map's budgets, the camera's motion, the relief's tops
    pub loading: &'a FrameLoading<'a>,
}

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

/// Where `Map::update` is on its way through the layers, from the bottom up
struct LayerWalk {
    /// The steps to draw so far
    steps: Vec<Step>,
    /// Whether tiles are still loading
    loading: bool,
    /// Where the ground's pages are composed
    at: PagesAt,
    /// The ground is drawn even with no raster layer: there is a relief, or a layer draws on the ground's tiles
    needs_ground: bool,
    /// The raster layers cut by a mask of data and draped on a 3D layer (`Map::draw_cut_rasters`)
    cut_rasters: Vec<(u32, Option<usize>)>,
    /// The layers before this index have their pages in the ground (`page_content_run`)
    paged_to: usize,
    /// Whether the ground drew those pages
    paged: bool,
}

/// What a frame's update asks while it goes: a layer prepared, a raster layer's part besides its tiles (its polar
/// caps), the canvas's columns of a layer of the swipe, the fog. Each is given the map as it stands
/// (its layers set aside while they are prepared)
pub trait FrameHooks<L: ?Sized, R> {
    /// Asks the host for a frame: pages or masks left for the next one
    fn redraw(&self);

    /// Prepares layer `layer` for the frame, the pages of the raster draped on it given; whether its content still
    /// loads
    fn prepare_layer(&mut self, map: &Map<L, R>, layer: &mut L, drape: Option<SourcePages<'_>>) -> bool;

    /// Prepares what raster layer `source` has besides its tiles (its polar caps)
    fn prepare_source(&mut self, _source: &mut L) {}

    /// The canvas's columns raster layer `id` shows in (a side of the swipe); `NO_COLUMNS` for the whole canvas
    fn columns(&self, _id: u32) -> [f32; 2] {
        NO_COLUMNS
    }

    /// The fog of the atmosphere over the ground at `view`: its color and range; none without an atmosphere
    fn fog(&self, _view: &View) -> Option<([f32; 3], [f32; 2])> {
        None
    }
}

impl<L: Layer + ?Sized, R: Relief + 'static> Map<L, R> {
    /// The frame's first step, at `now` (ms): what the tasks of the relief and of the layers gave, taken in
    /// (a layer hidden meanwhile keeps it)
    pub fn take_results(&mut self, now: f64) {
        if let Some((terrain, _)) = &mut self.terrain {
            terrain.take_results(now);
        }
        for (_, layer) in self.layers.all_mut() {
            layer.take_results(now);
        }
    }

    /// The frame's selection step, at `now` (ms): the relief's tiles and the layers' that `view` wants, `heights` (the
    /// relief's round a viewshed's observers and the projectors) and the masks of data loaded off the view too
    pub fn stream(&mut self, view: &View, now: f64, heights: Vec<TileId>) {
        if let Some((terrain, _)) = &mut self.terrain {
            terrain.set_around(heights);
        }
        load_data_masks(&mut self.layers);
        self.each_loading(now, |layer, loading| layer.stream(view, loading));
    }

    /// The frame's upload step, at `now` (ms), its time opened (`start_uploads`): the tiles come to the relief and to
    /// the layers holding a queue of their own copied to the GPU, each until `uploads_until`, one at least
    pub fn upload(&mut self, gpu: &dyn Gpu, now: f64) {
        self.each_loading(now, |layer, loading| layer.upload(gpu, loading));
    }

    /// Runs `step` on the relief, then on each layer shown from the bottom up and on the hidden masks, with what they
    /// read of the frame
    fn each_loading(&mut self, now: f64, mut step: impl FnMut(&mut dyn Layer, &FrameLoading<'_>)) {
        let moving = self.nav.moving(now);
        let loading = FrameLoading {
            flight: self
                .nav
                .preload_view
                .as_ref()
                .map(|(generation, view)| (*generation, view)),
            relief_tops: &self.nav.relief_tops,
            ..self.frame_loading((now, moving), None, ReliefTops::flat())
        };

        if let Some((terrain, _)) = &mut self.terrain {
            step(terrain, &loading);
        }
        for (_, layer) in self.layers.iter_mut() {
            step(layer, &loading);
        }
        for id in hidden_masks(&self.layers) {
            if let Some(layer) = self.layers.by_id_mut(id) {
                step(layer, &loading);
            }
        }
    }

    /// Lists the draws of the view of `inputs`, the frame's tiles selected and uploaded: the relief (and round
    /// `around`'s tiles, a viewshed's observers and the projectors), then the layers in their order, the
    /// consecutive raster layers shown in the same columns of the canvas drawn over the relief in one draw of the
    /// ground (their pages composed: `renderer::ground_pages`), the relief under everything even when no raster draws it
    /// first. The steps to draw, and whether tiles are still loading
    pub fn update(
        &mut self,
        inputs: &FrameInputs<'_>,
        around: &[TileId],
        hooks: &mut impl FrameHooks<L, R>,
    ) -> (Vec<Step>, bool) {
        self.ground.begin_frame();

        let relief_loading = self
            .terrain
            .as_mut()
            .is_some_and(|(terrain, _)| terrain.update(inputs.frame, inputs.loading));
        // Taken out while they prepare: the rasters get the relief to drape on
        let mut layers = std::mem::take(&mut self.layers);

        let sources_loading = prepare_sources(inputs, &mut layers, hooks);

        read_data_masks(&mut layers);

        let mut steps = Vec::new();
        // The layers that cut a raster layer with their polygons (a vector tile layer): their pages drawn first, off
        // the frame, these layers at the bottom of the stack and out of what follows
        let at = PagesAt {
            zoom: self.nav.camera.zoom,
            bearing: self.nav.camera.bearing,
            over_relief: self.terrain.is_some(),
        };
        let masks = draw_polygon_masks(self, &mut layers, inputs, at, hooks, &mut steps);
        // The rasters cut by a mask of data and draped on a 3D layer: their pages cut before a layer reads them
        let cut_rasters = self.draw_cut_rasters(&mut layers, inputs, &mut steps);
        let mut walk = LayerWalk {
            steps,
            loading: relief_loading || sources_loading || masks.loading,
            at,
            needs_ground: at.over_relief || layers.iter().any(|(_, layer)| layer.draws_on_ground()),
            cut_rasters,
            paged_to: 0,
            paged: false,
        };

        self.draw_first_ground(&layers, masks.count, inputs, hooks, &mut walk);

        let mut index = masks.count;

        while index < layers.len() {
            if layers[index].1.ground_source().is_some() {
                index = self.draw_raster_run(&mut layers, index, inputs, hooks, &mut walk);
            } else {
                self.prepare_layer(&mut layers, index, inputs, hooks, &mut walk);
                index += 1;
            }
        }

        // A mask's tiles arrived in this frame, after the layers they cut read them: their pages in the next
        let masks_late = data_masks_changed(&layers);

        self.layers = layers;
        // Pages past the frame's budget (`draping`): composed in the next frames, the camera still or not
        if self.ground.pages_late() || masks_late {
            walk.loading = true;
            hooks.redraw();
        }
        self.draw_relief_around(inputs, around);
        if let Some((terrain, _)) = &self.terrain {
            terrain.finish();
        }

        (walk.steps, walk.loading)
    }

    /// Draws the ground under the layers from `first` on when no raster layer draws it first: the relief is under
    /// everything, and the layers on the ground draw its tiles again. A vector style with no raster layer under it
    /// draws into its pages, on flat ground as over the relief
    fn draw_first_ground(
        &mut self,
        layers: &Layers<Box<L>>,
        first: usize,
        inputs: &FrameInputs<'_>,
        hooks: &impl FrameHooks<L, R>,
        walk: &mut LayerWalk,
    ) {
        let run = page_content_run(layers, first, walk.at, None, |id| hooks.columns(id));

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
            walk.paged = self.draw_page_content(inputs, &run.page_content, hooks, &mut walk.steps);
        }
        // No page: the ground alone all the same
        if whole && !walk.paged {
            walk.steps.push(Step::Rasters(self.draw_ground_alone(inputs)));
        }
    }

    /// Prepares layer `index`, which is no raster layer, with the ground's pages under it and the raster draped on it
    fn prepare_layer(
        &mut self,
        layers: &mut Layers<Box<L>>,
        index: usize,
        inputs: &FrameInputs<'_>,
        hooks: &mut impl FrameHooks<L, R>,
        walk: &mut LayerWalk,
    ) {
        // A layer drawing into the ground's pages past those of the layers before it (a layer drawn into the frame in
        // between, another opacity, another side of a swipe): pages of its own, over what is drawn so far
        if index >= walk.paged_to
            && let Some(run) = page_content_run(layers, index, walk.at, None, |id| hooks.columns(id))
        {
            walk.paged = self.draw_page_content(inputs, &run.page_content, hooks, &mut walk.steps);
            walk.paged_to = run.end;
        }

        let Some((layer, drape)) = layer_and_drape(layers, index) else {
            return;
        };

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

        walk.loading |= hooks.prepare_layer(self, layer, drape);
        walk.steps.push(Step::Layer(index));
    }

    /// Draws the consecutive raster layers from `start` on, a draw of the ground for those shown in the same columns:
    /// the index past them
    fn draw_raster_run(
        &mut self,
        layers: &mut Layers<Box<L>>,
        start: usize,
        inputs: &FrameInputs<'_>,
        hooks: &mut impl FrameHooks<L, R>,
        walk: &mut LayerWalk,
    ) -> usize {
        let end = layers[start..]
            .iter()
            .position(|(_, layer)| layer.ground_source().is_none())
            .map_or(layers.len(), |count| start + count);
        // What the layers after them draw into their pages (a vector style's fills and lines), those shown as the last
        // of them on the ground is (its columns of the canvas)
        let under = columns_under(&layers[start..end], hooks);
        let run = page_content_run(layers, end, walk.at, under, |id| hooks.columns(id));
        let page_content = run.as_ref().map(|run| &run.page_content);
        let rasters = layers.iter_mut().skip(start).take(end - start).map(|(_, layer)| layer);
        let draws = self.draw_rasters(rasters, inputs, page_content, hooks);

        walk.paged = !draws.is_empty();
        // No raster layer of theirs on the ground: the pages of the layers after them alone
        if let (true, Some(page_content)) = (draws.is_empty(), page_content) {
            walk.paged = self.draw_page_content(inputs, page_content, hooks, &mut walk.steps);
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
    fn draw_relief_around(&mut self, inputs: &FrameInputs<'_>, around: &[TileId]) {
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
        hooks: &impl FrameHooks<L, R>,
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
            hooks.fog(inputs.frame.view),
            Some((page_content, tiles)),
        );

        steps.extend(draw.map(Step::Rasters));

        draw.is_some()
    }

    /// The relief round the viewshed's observers and the projectors as one list (`Ground::relief_list(true)`, the
    /// draws `update` recorded round `around`'s tiles and the frame's tiles kept there), drawn into the
    /// observers' and the projectors' depths in place of the camera's; none on flat ground, or while no depth is drawn
    /// from a point (`observing`: no viewshed's observer, no projector throwing an image)
    #[must_use]
    pub fn observed_relief(&self, observing: bool) -> Option<isard_graphic_engine::renderer::draw::DrawList> {
        (observing && self.terrain.is_some()).then(|| self.ground.relief_list(true))
    }

    /// Records the pages of each raster layer cut by a mask of data and draped on a 3D layer (`Ground::draw_cut`),
    /// their steps before any layer's: its id and its draw (none where the GPU makes no such pages)
    fn draw_cut_rasters(
        &mut self,
        layers: &mut Layers<Box<L>>,
        inputs: &FrameInputs<'_>,
        steps: &mut Vec<Step>,
    ) -> Vec<(u32, Option<usize>)> {
        let clock = self.clock(inputs.frame.now);
        let ids: Vec<u32> = data_masked(layers)
            .into_iter()
            .map(|(id, _)| id)
            .filter(|&id| is_draped(layers, id))
            .collect();

        ids.into_iter()
            .filter_map(|id| {
                let draw = self.ground.draw_cut(inputs.frame.gpu, raster_mut(layers, id)?, clock);

                steps.extend(draw.map(Step::Rasters));

                Some((id, draw))
            })
            .collect()
    }

    /// The tiles of the ground raster layer `i` of `layers` is drawn over in this frame, with the consecutive raster
    /// layers shown in the same columns (`draw_rasters`), prepared already
    pub(super) fn tiles_under(
        &mut self,
        layers: &Layers<Box<L>>,
        i: usize,
        inputs: &FrameInputs<'_>,
        at: PagesAt,
        hooks: &impl FrameHooks<L, R>,
    ) -> Vec<Tile> {
        let is_layer = |(_, layer): &(u32, Box<L>)| layer.ground_source().is_none();
        let start = layers[..i].iter().rposition(is_layer).map_or(0, |k| k + 1);
        let end = layers[i..].iter().position(is_layer).map_or(layers.len(), |k| i + k);
        let stack: Vec<(u32, &dyn Raster)> = layers[start..end]
            .iter()
            .filter_map(|(id, layer)| Some((*id, layer.ground_source().filter(|source| source.on_ground())?)))
            .collect();
        let under = columns_under(&layers[start..end], hooks);
        let page_content = page_content_run(layers, end, at, under, |id| hooks.columns(id)).is_some();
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
        hooks: &mut impl FrameHooks<L, R>,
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
        let fog = hooks.fog(inputs.frame.view);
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
fn columns_under<L: Layer + ?Sized, R>(rasters: &[(u32, Box<L>)], hooks: &impl FrameHooks<L, R>) -> Option<[f32; 2]> {
    rasters.iter().rev().find_map(|(id, layer)| {
        layer
            .ground_source()
            .is_some_and(Raster::on_ground)
            .then(|| hooks.columns(*id))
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

/// Prepares the raster layers, on the ground or off it, before what draws them: their columns of the canvas, their polar
/// caps; and the hidden masks, which no one draws. Whether tiles are still loading
fn prepare_sources<L: Layer + ?Sized, R>(
    inputs: &FrameInputs<'_>,
    layers: &mut Layers<Box<L>>,
    hooks: &mut impl FrameHooks<L, R>,
) -> bool {
    let mut loading = false;

    for (id, layer) in layers.iter_mut() {
        if let Some(source) = layer.ground_source_mut() {
            source.set_columns(hooks.columns(id));
            hooks.prepare_source(layer);
            loading |= layer.update(inputs.frame, inputs.loading);
        }
    }
    for id in hidden_masks(layers) {
        if let Some(layer) = layers.by_id_mut(id) {
            loading |= layer.update(inputs.frame, inputs.loading);
        }
    }

    loading
}

/// A layer, and the raster layer draped on it with its id
type LayerAndDrape<'a, L> = (&'a mut L, Option<(u32, &'a dyn Raster)>);

/// Layer `index` of `layers` (None for a raster layer) and the raster layer draped on it (`Layer::drape`) with its id,
/// when that one is shown: hidden, it is off the 3D layers as it is off the ground
fn layer_and_drape<L: Layer + ?Sized>(layers: &mut Layers<Box<L>>, index: usize) -> Option<LayerAndDrape<'_, L>> {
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
    use crate::map::layer::FrameScene;
    use isard_graphic_engine::renderer::graph::Layering;
    use isard_graphic_engine::streaming::budgets::Unloadable;

    /// A layer holding tiles of 10 bytes each, drawn last at the frames given
    struct Tiles(Vec<u64>);

    impl Layer for Tiles {
        fn update(&mut self, _frame: &LayerFrame<'_, View, KeptAltitudes>, _loading: &FrameLoading<'_>) -> bool {
            false
        }

        fn lists<'a>(&'a self, _scene: &mut FrameScene<'a>, _layering: Layering) {}

        fn gpu_bytes(&self) -> usize {
            10 * self.0.iter().filter(|&&last| last != u64::MAX).count()
        }

        fn unloadable(&self, frame: u64, layer: usize, out: &mut Vec<Unloadable<(usize, usize)>>) {
            out.extend(
                self.0
                    .iter()
                    .enumerate()
                    .filter(|&(_, &last)| last < frame)
                    .map(|(tile, &last)| (last, 10, (layer, tile))),
            );
        }

        fn unload(&mut self, tile: usize) {
            self.0[tile] = u64::MAX;
        }
    }

    #[test]
    fn past_its_budget_the_tiles_drawn_least_recently_go_first() {
        let mut layers = Layers::default();

        layers.add(Tiles(vec![3, 1, 5, 2]));

        // 40 bytes held, 25 allowed: back under 90 % of it (22), the tiles of frames 1, 2 and 3 unloaded, never frame
        // 5's (this frame's)
        assert_eq!(keep_to_budget(&mut layers, 5, 25), 10);
        assert_eq!(layers[0].1.0, vec![u64::MAX, u64::MAX, 5, u64::MAX]);
    }

    #[test]
    fn layers_sharing_a_budget_give_up_their_oldest_tiles_whichever_holds_them() {
        let mut layers = Layers::default();

        layers.add(Tiles(vec![4, 1]));
        layers.add(Tiles(vec![3, 2]));

        // 40 bytes over a budget of 30: down to 27, the tiles of frames 1 and 2 go, one of each layer
        assert_eq!(keep_to_budget(&mut layers, 9, 30), 20);
        assert_eq!(layers[0].1.0, vec![4, u64::MAX]);
        assert_eq!(layers[1].1.0, vec![3, u64::MAX]);
    }

    #[test]
    fn under_its_budget_nothing_is_unloaded() {
        let mut layers = Layers::default();

        layers.add(Tiles(vec![1, 2]));

        assert_eq!(keep_to_budget(&mut layers, 9, 20), 20);
        assert_eq!(layers[0].1.0, vec![1, 2]);
    }

    /// Pages at zoom 10, north up, on flat ground
    const AT: PagesAt = PagesAt {
        zoom: 10.0,
        bearing: 0.0,
        over_relief: false,
    };

    /// The whole canvas
    const UNCLIPPED: [f32; 2] = NO_COLUMNS;

    /// A layer that records the ids it was asked to forget
    #[derive(Default)]
    struct Linked(Vec<u32>);

    impl Layer for Linked {
        fn update(&mut self, _frame: &LayerFrame<'_, View, KeptAltitudes>, _loading: &FrameLoading<'_>) -> bool {
            false
        }

        fn lists<'a>(&'a self, _scene: &mut FrameScene<'a>, _layering: Layering) {}

        fn forget(&mut self, id: u32) {
            self.0.push(id);
        }
    }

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

    #[test]
    fn a_layer_moved_to_the_bottom_then_removed_is_forgotten_by_the_others() {
        let mut layers: Layers<Box<Linked>> = Layers::default();

        layers.add(Box::default());

        let gone = layers.add(Box::default());

        layers.move_to_bottom(gone);
        assert_eq!(layers.first().map(|(id, _)| *id), Some(gone));

        layers.remove(gone);

        let Some((_, left)) = layers.first() else {
            unreachable!("a layer left");
        };

        assert_eq!(layers.len(), 1);
        assert_eq!(left.0, vec![gone]);
    }
}
