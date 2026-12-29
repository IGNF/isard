//! The scene of a frame assembled from the map, once for every host (the page's engine, the native application): what
//! each step of the frame lists, the layers' lists written in their order, the analyses' lists, the raster layers'
//! draws into their pages, the layers' computations, the labels placed. A host adds what is its own (its backdrop,
//! its shadows, its effects) and hands the scene to the renderer's walk (`isard_graphic_engine::renderer::frame::walk`).
//!
//! It lives beside `LayeredMap` and not in `isard-map`: it names the raster layers, the labels and the analyses, which
//! the map, under them, cannot.

use super::{LayeredMap, Layers};
use crate::labels::placing::{Placement, Placing};
use crate::relief::ground_layer::GroundLayer;
use crate::relief::layer::ReliefLayer;
use crate::xyz::host::RasterHost;
use crate::xyz::layer::as_raster;
use isard_graphic_engine::renderer::compute::{DispatchList, Dispatched};
use isard_graphic_engine::renderer::custom::ground::OverGround;
use isard_graphic_engine::renderer::draw::{DrawList, Pass, Passes, Placeholder, Resources};
use isard_graphic_engine::renderer::frame::SceneAnalyses;
use isard_graphic_engine::renderer::graph::{Counted, Drawn, Layering, Listed, Part};
use isard_graphic_engine::renderer::pages::slots::SlotDrawing;
use isard_graphic_engine::renderer::view::NO_CLIP;
use isard_map::camera::View;
use isard_map::ground::tiles::ground_view;
use isard_map::map::Map;
use isard_map::map::layer::{FrameScene, Layer};
use isard_map::map::update::{FrameInputs, Step};

/// What a step of the frame (`isard_map::map::update::Step`) lists in the scene
pub enum Listing<'a> {
    /// A layer its host draws itself, in its place among the layers: the host's part, numbered by the layer's index
    HostPart(Placeholder),
    /// A layer writing its own lists (`Layer::lists`), by its index
    Layer(usize),
    /// A draw of the ground (consecutive raster layers, or the relief alone), by its index, and its list seen from
    /// the frame's view
    Ground(usize, DrawList),
    /// A ground layer, by its index: the ground's tiles drawn again, from the map's ground and the layer's inputs
    OverGround(usize, OverGround<'a>),
}

impl<L: Layer + ?Sized, H: RasterHost> LayeredMap<L, H> {
    /// What each of the frame's `steps` lists, in their order, seen from `view`. `host_part` says of a layer
    /// the passes its host draws it in itself, None for a layer writing its lists
    pub fn listings(&self, steps: &[Step], view: &View, host_part: impl Fn(&L) -> Option<Passes>) -> Vec<Listing<'_>> {
        steps
            .iter()
            .filter_map(|step| match *step {
                Step::Rasters(draw) => Some(Listing::Ground(draw, self.map.ground.list(draw, &ground_view(view)))),
                Step::Layer(index) => {
                    let (_, layer) = self.map.layers.get(index)?;

                    if let Some(passes) = host_part(&**layer) {
                        return Some(Listing::HostPart(Placeholder::new(index as u32, passes)));
                    }

                    let on_ground = layer
                        .as_any()
                        .and_then(<dyn std::any::Any>::downcast_ref::<GroundLayer>);

                    Some(on_ground.map_or(Listing::Layer(index), |on_ground| {
                        Listing::OverGround(index, on_ground.draws.over(&self.map.ground))
                    }))
                }
            })
            .collect()
    }

    /// Writes the lists of `listings` into `scene.layers`, in their order: a host's part, a draw of the ground after
    /// its pages composed off the frame, or what a layer writes itself. Each layer is laid as its state says (on the
    /// copies of the world, above the shadows) in the columns of the canvas `columns` gives for its id (its side of a
    /// swipe; None: the whole canvas)
    pub fn write_lists<'a>(
        &'a self,
        listings: &'a [Listing<'a>],
        columns: impl Fn(u32) -> Option<[f32; 2]>,
        scene: &mut FrameScene<'a>,
    ) {
        let layers = &self.map.layers;
        let ground = &self.map.ground;
        let layering = |id: u32, layer: &L| Layering {
            repeats: layer.repeats_on_world_copies(),
            above_shadows: layer.above_shadows(),
            columns: columns(id),
            counted: Counted::Layer(id),
        };

        for listing in listings {
            match listing {
                Listing::HostPart(placeholder) => {
                    let Some((id, layer)) = placeholder.backend().and_then(|index| layers.get(index as usize)) else {
                        continue;
                    };

                    scene.layers.push(Listed {
                        list: &placeholder.list,
                        resources: placeholder,
                        layering: layering(*id, layer),
                    });
                }
                Listing::Ground(draw, list) => {
                    scene
                        .layers
                        .extend(ground.compositions(*draw).into_iter().map(Listed::from));
                    scene.layers.push((list, ground as &dyn Resources).into());
                }
                Listing::Layer(index) => {
                    if let Some((id, layer)) = layers.get(*index) {
                        layer.lists(scene, layering(*id, layer));
                    }
                }
                Listing::OverGround(index, over) => {
                    if let (Some((id, layer)), Some(on_ground)) = (layers.get(*index), over.list()) {
                        scene.layers.push(Listed {
                            list: on_ground,
                            resources: over,
                            layering: layering(*id, layer),
                        });
                    }
                }
            }
        }
    }

    /// What the analyses draw in the frame: the viewshed's passes; the lines of sight's outlines, then the viewshed's
    /// cones'
    #[must_use]
    pub fn analyses(&self) -> SceneAnalyses<'_, View> {
        SceneAnalyses {
            observer_depths: self.viewshed.observer_depths(),
            comparisons: self.viewshed.comparisons(),
            outlines: [self.sights.lists(), self.viewshed.outlines()].concat(),
            tints: self.viewshed.tints(),
        }
    }

    /// What the raster layers draw into their pools' pages this frame, before anything reads them: their tiles of
    /// another grid and their masks, their polar caps (`isard_graphic_engine::renderer::pages::slots`); none on a
    /// frame without a tile arrived
    #[must_use]
    pub fn slot_drawings(&self) -> Vec<SlotDrawing<'_>> {
        self.map
            .layers
            .iter()
            .filter_map(|(_, layer)| as_raster::<L, H>(&**layer))
            .flat_map(|source| {
                let caps = source.caps.as_ref().map(crate::xyz::caps::Caps::drawing);

                std::iter::once(source.slot_drawing()).chain(caps)
            })
            .filter(|slot_drawing| slot_drawing.jobs.stages().next().is_some())
            .collect()
    }

    /// The layers' computations of the frame, run before their draws (the 3D Tiles' splats sorted and projected)
    #[must_use]
    pub fn dispatches(&self) -> Vec<(&DispatchList, &dyn Dispatched)> {
        self.map
            .layers
            .iter()
            .filter_map(|(_, layer)| layer.dispatches())
            .collect()
    }
}

/// A node for each list `slot_drawings` draw into their pools' pages, off the frame, from `view`
#[must_use]
pub fn page_nodes<'a>(slot_drawings: &'a [SlotDrawing<'a>], view: &'a View) -> Vec<Drawn<'a, View>> {
    slot_drawings
        .iter()
        .flat_map(|slot_drawing| {
            slot_drawing.jobs.stages().filter_map(move |list| {
                Some(Drawn {
                    view,
                    off_camera: false,
                    clip: NO_CLIP,
                    target: Some(Resources::offscreen(slot_drawing, list)?),
                    parts: vec![Part {
                        node: "raster slots",
                        pass: Pass::Offscreen,
                        lists: vec![(list, slot_drawing as &dyn Resources).into()],
                        copies: &[],
                    }],
                })
            })
        })
        .collect()
}

/// Places the labels of `layers` (the map's, set aside while they are prepared) for the frame of `inputs`, before the
/// layers are prepared, from the top layer down: a label shows only where none placed before it does. Whether a
/// frame is wanted (a layer waits for what is placed, or the placement goes on over the next frames)
pub fn place_labels<H: RasterHost>(
    placement: &mut Placement,
    map: &Map<dyn Layer, ReliefLayer<H>>,
    layers: &mut Layers<dyn Layer>,
    inputs: &FrameInputs<'_>,
    placing: Placing,
) -> bool {
    let relief = map
        .terrain
        .as_ref()
        .and_then(|(source, exaggeration)| isard_map::ground::frame_relief(source, *exaggeration));

    placement.place(
        &mut crate::labels::layer::symbol_layers_mut(layers),
        (&map.nav.camera, inputs.frame.view),
        relief,
        (inputs.frame.now, inputs.loading.moving),
        placing,
        // The clock itself, not the frame's time: it bounds the time the placement takes
        &H::now,
    )
}
