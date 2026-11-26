//! The draw lists' backend on wgpu: a layer's list (`isard_core::draw::DrawList`, made by its `prepare`) encoded into
//! a pass of the frame (`encode`, or a part of it: `encode_part`), each material drawn with its pipelines
//! (`Materials`, made from their description: `steps`), each draw with what its handles name (`Resources`): the
//! buffers and tables of the GPU's memory (`memory`)

pub mod blocks;
pub mod groups;
pub mod memory;
pub mod steps;

use crate::layer::Encode;
use crate::render::Shared;
use isard_core::draw::{self, Draw, DrawList, Material, Mesh, Pass};
use std::cell::OnceCell;
use std::ops::Range;
use std::rc::Rc;

/// The groups a draw binds after the view's (1 to 3): the overlay's, the features', its material's own; each with its
/// dynamic offset when its layout has one (a vector style's sublayer's slot). Groups are shared objects: a clone costs a
/// count, and two clones of one group are equal
pub type Groups = [Option<(wgpu::BindGroup, Option<u32>)>; 3];

/// What a layer holds for the handles of its list
pub trait Resources {
    /// The mesh `draw` draws; None when it is gone (the draw left out)
    fn mesh(&self, draw: &Draw) -> Option<Mesh<'_>>;

    /// The groups of `draw`'s bindings (and of its mesh's, when some are bound per mesh: a vector tile's), made by the
    /// backend from what they bind (`shared.memory`); None when they are gone or not made yet (the draw left out)
    fn groups(&self, draw: &Draw, shared: &Shared) -> Option<Groups>;
}

/// A layer on the core's resources (`isard_core::draw::Resources`): its meshes by handle, its groups made here from
/// their description (`groups`)
impl<T: draw::Resources> Resources for T {
    fn mesh(&self, draw: &Draw) -> Option<Mesh<'_>> {
        draw::Resources::mesh(self, draw)
    }

    fn groups(&self, draw: &Draw, shared: &Shared) -> Option<Groups> {
        groups_of(draw.material, &self.bindings(draw)?, shared)
    }
}

/// A custom material's pipelines and the layout of its group (1), its textures' (`custom::CustomMaterial::textures`)
pub struct Custom {
    pub steps: Rc<steps::Steps>,
    pub layout: Rc<wgpu::BindGroupLayout>,
}

/// A list's resources of the frame graph's (`isard_scene::graph::walk`), behind the core's trait
pub struct Walked<'a>(pub &'a dyn draw::Resources);

impl Resources for Walked<'_> {
    fn mesh(&self, draw: &Draw) -> Option<Mesh<'_>> {
        self.0.mesh(draw)
    }

    fn groups(&self, draw: &Draw, shared: &Shared) -> Option<Groups> {
        groups_of(draw.material, &self.0.bindings(draw)?, shared)
    }
}

/// The groups of a draw's bindings (of `material`), made by the backend from what they bind: one function for every
/// layer's (not a copy per layer type, as the generic `Resources` above would make of it)
#[inline(never)]
#[expect(clippy::too_many_lines, reason = "an arm a kind of bindings, each a line or a few")]
fn groups_of(material: Material, bindings: &draw::Bindings<'_>, shared: &Shared) -> Option<Groups> {
    match *bindings {
        draw::Bindings::Blocks {
            overlay,
            features,
            batch,
        } => Some([
            Some((groups::overlay(shared, &overlay), overlay.offset)),
            Some((groups::features(shared, &features), features.offset)),
            Some((groups::blocks(shared, &batch)?, batch.offset)),
        ]),
        draw::Bindings::Tiles {
            overlay,
            features,
            sublayer,
        } => Some([
            Some((groups::overlay(shared, &overlay), overlay.offset)),
            Some((groups::tile_features(shared, &features), features.offset)),
            Some((groups::vector_sublayers(shared, &sublayer)?, sublayer.offset)),
        ]),
        draw::Bindings::Models {
            overlay,
            primitive,
            image,
        } => Some([
            Some((groups::overlay(shared, &overlay), overlay.offset)),
            Some((groups::models(shared, &primitive)?, primitive.offset)),
            Some((groups::model_image(shared, &image)?, None)),
        ]),
        draw::Bindings::Symbols {
            overlay,
            symbols,
            scene,
        } => Some([
            Some((groups::overlay(shared, &overlay), overlay.offset)),
            Some((groups::symbols(shared, &symbols)?, symbols.offset)),
            Some((groups::symbols_scene(shared, &scene)?, None)),
        ]),
        draw::Bindings::Flow { overlay, flow } => Some([
            Some((groups::overlay(shared, &overlay), overlay.offset)),
            Some((groups::flow(shared, &flow)?, flow.offset)),
            None,
        ]),
        draw::Bindings::Network { overlay, network } => Some([
            Some((groups::overlay(shared, &overlay), overlay.offset)),
            Some((groups::network(shared, &network)?, network.offset)),
            None,
        ]),
        draw::Bindings::Volumes {
            overlay,
            features,
            heights,
        } => Some([
            Some((groups::overlay(shared, &overlay), overlay.offset)),
            Some((groups::features(shared, &features), features.offset)),
            Some((groups::volumes(shared, &heights)?, None)),
        ]),
        draw::Bindings::Fills { fills, features } => Some([
            Some((groups::fills(shared, &fills)?, fills.offset)),
            Some((groups::features(shared, &features), features.offset)),
            None,
        ]),
        draw::Bindings::Lines {
            overlay,
            features,
            lines,
        } => Some([
            Some((groups::overlay(shared, &overlay), overlay.offset)),
            Some((groups::features(shared, &features), features.offset)),
            Some((groups::lines(shared, &lines)?, lines.offset)),
        ]),
        draw::Bindings::Circles {
            overlay,
            features,
            circles,
        } => Some([
            Some((groups::overlay(shared, &overlay), overlay.offset)),
            Some((groups::features(shared, &features), features.offset)),
            Some((groups::circles(shared, &circles)?, circles.offset)),
        ]),
        // Drawn by their own passes (`RasterPass`, `Backdrop`), in the frame's order, their one group of their
        // layout
        draw::Bindings::Tiles3d { layer, tile, image } => Some([
            Some((groups::tiles3d_layer(shared, &layer)?, layer.offset)),
            Some((groups::tiles3d_tile(shared, &tile)?, None)),
            Some((groups::tiles3d_image(shared, &image)?, None)),
        ]),
        #[cfg(not(feature = "webgl"))]
        draw::Bindings::Splats { layer, tile, data } => Some([
            Some((groups::tiles3d_layer(shared, &layer)?, layer.offset)),
            Some((groups::tiles3d_tile(shared, &tile)?, None)),
            Some((
                groups::splats_data(shared, &shared.materials.kernels.get()?.data_layout, &data),
                None,
            )),
        ]),
        #[cfg(not(feature = "webgl"))]
        draw::Bindings::SplatsAlone { layer, depth } => {
            let kernels = shared.materials.kernels.get()?;

            Some([
                Some((groups::tiles3d_layer(shared, &layer)?, layer.offset)),
                Some((kernels.empty_group.clone(), None)),
                Some((groups::splats_depth(shared, &kernels.depth_layout, &depth)?, None)),
            ])
        }
        #[cfg(not(feature = "webgl"))]
        draw::Bindings::SplatsCompose { laid } => Some([
            Some((
                groups::splats_laid(shared, &shared.materials.kernels.get()?.laid_layout, &laid)?,
                None,
            )),
            None,
            None,
        ]),
        #[cfg(feature = "webgl")]
        draw::Bindings::Splats { .. } | draw::Bindings::SplatsAlone { .. } | draw::Bindings::SplatsCompose { .. } => {
            None
        }
        draw::Bindings::Points { points } => {
            Some([Some((groups::points(shared, &points)?, points.offset)), None, None])
        }
        draw::Bindings::Edl { edl } => Some([Some((groups::edl(shared, &edl)?, None)), None, None]),
        draw::Bindings::DepthCopy { copy } => Some([Some((groups::depth_copy(shared, &copy)?, None)), None, None]),
        draw::Bindings::Ground { ground } => Some([
            Some((
                groups::ground(shared, &shared.materials.ground.get()?.layout, &ground),
                ground.offset,
            )),
            None,
            None,
        ]),
        draw::Bindings::Heat { heat } => Some([
            Some((
                groups::heat(shared, &shared.materials.network.get()?.heat_layout, &heat),
                heat.offset,
            )),
            None,
            None,
        ]),
        draw::Bindings::VectorGround { points } => {
            Some([Some((groups::vector_points(shared, &points)?, None)), None, None])
        }
        draw::Bindings::VectorPixels {
            overlay,
            features,
            pixels,
        } => Some([
            Some((groups::overlay(shared, &overlay), overlay.offset)),
            Some((groups::tile_features(shared, &features), features.offset)),
            Some((groups::vector_pixels(shared, &pixels)?, None)),
        ]),
        draw::Bindings::None => Some([None, None, None]),
        draw::Bindings::Custom { material, group } => {
            let layout = shared.materials.custom.borrow().get(&material)?.layout.clone();
            let samplers = shared.materials.custom_samplers.get()?;

            Some([
                Some((groups::custom(shared, (&layout, samplers), &group)?, None)),
                None,
                None,
            ])
        }
        draw::Bindings::Shade { shade } => {
            let pipelines = shared.materials.shade.get()?;

            Some([
                Some((
                    groups::shade(
                        shared,
                        &pipelines.layout,
                        &shade,
                        (&pipelines.samplers.0, &pipelines.samplers.1),
                    ),
                    None,
                )),
                None,
                None,
            ])
        }
        // The backdrop's uniforms alone, at 0, in its material's layout
        draw::Bindings::Own { group } => Some([
            Some((
                groups::own_uniforms(shared, &shared.materials.backdrop.get()?.of(material).1, &group),
                None,
            )),
            None,
            None,
        ]),
    }
}

/// The pipelines of each material, made with the first layer drawing it
#[derive(Default)]
pub struct Materials {
    /// A vector layer's pixels' colors over the relief and its ground points (`Material::VectorPixels`,
    /// `Material::VectorGround`), made with the vector tiles' pipelines, whose groups they bind
    pub vector_pixels: OnceCell<steps::Steps>,
    pub vector_ground: OnceCell<steps::Steps>,
    /// A raster mask's (`Material::RasterMask`), binding nothing, made with the first raster layer masked
    pub raster_mask: OnceCell<steps::Steps>,
    /// The shadows' and the night's (`Material::Shade`), made with the first sun
    pub shade: OnceCell<Rc<crate::engine::scene::ShadePipelines>>,
    /// The backdrop's (`Material::Space`, `Atmosphere`, `Globe`), made with it
    pub backdrop: OnceCell<Rc<crate::render::passes::backdrop::Pipelines>>,
    /// The ground's (`Material::Ground`), made with the raster pass
    pub ground: OnceCell<Rc<crate::render::layers::raster::pass::Pipelines>>,
    /// An extrusion layer's blocks (`draw::Blocks::Batches`)
    pub blocks: OnceCell<Rc<blocks::Pipelines>>,
    /// A vector style's (its blocks, fills, lines, glow, circles), made with the vector tiles' pipelines, whose
    /// groups they bind
    pub tiles: OnceCell<steps::Steps>,
    /// A circle layer's (`Material::Circles`)
    pub circles: OnceCell<Rc<crate::render::layers::features::circles::Pipelines>>,
    /// A model layer's (`Material::Models`)
    pub models: OnceCell<Rc<crate::render::layers::models::Pipelines>>,
    /// A symbol layer's (`Material::Symbols`)
    pub symbols: OnceCell<Rc<crate::render::layers::symbols::Pipelines>>,
    /// A flow's (`Material::Flow`)
    pub flow: OnceCell<Rc<crate::render::layers::flow::Pipelines>>,
    /// A network's (`Material::Network`)
    pub network: OnceCell<Rc<crate::render::layers::network::Pipelines>>,
    /// A volume layer's (`Material::Volumes`)
    pub volumes: OnceCell<Rc<crate::render::layers::features::volumes::Pipelines>>,
    /// A fill layer's (`Material::Fills`)
    pub fills: OnceCell<Rc<crate::render::layers::features::fills::Pipelines>>,
    /// A line layer's (`Material::Lines`)
    pub lines: OnceCell<Rc<crate::render::layers::features::lines::Pipelines>>,
    /// A 3D Tiles layer's meshes and points (`Material::Tiles3d`, `Material::TilePoints`)
    pub tiles3d: OnceCell<Rc<crate::render::layers::tiles3d::materials::Pipelines>>,
    /// A point cloud's (`Material::Points`)
    pub points: OnceCell<Rc<crate::render::layers::points::Pipelines>>,
    /// The camera's depth copied (`Material::DepthCopy`)
    pub depth_copy: OnceCell<Rc<crate::render::passes::depth_copy::Pipelines>>,
    /// The custom materials' pipelines (`Material::Custom`), each made when first drawn, let go once no layer holds
    /// its material (`custom::in_use`, `sweep_custom`); and the layout of their group (1)
    pub custom: std::cell::RefCell<std::collections::HashMap<draw::custom::CustomId, Custom>>,
    /// The custom materials' samplers: linear (`isard_linear`) and nearest (`isard_nearest`)
    pub custom_samplers: OnceCell<(wgpu::Sampler, wgpu::Sampler)>,
    /// Its splats' kernels and material (`compute::Kernel::Splats*`, `Material::Splats`; WebGPU and native)
    #[cfg(not(feature = "webgl"))]
    pub kernels: OnceCell<Rc<crate::render::layers::tiles3d::kernels::Kernels>>,
}

impl Materials {
    /// The pipelines `material` is drawn with in `pass`, in turn, each over all the run's draws (a translucent
    /// material's depth, then its colors); `clipped`, their variants cut by the clipping volume. None before the first
    /// layer of the material made them
    fn steps(&self, material: Material, pass: Pass, clipped: bool) -> &[wgpu::RenderPipeline] {
        let steps = match material {
            Material::Blocks {
                source: draw::Blocks::Batches,
                ..
            } => self.blocks.get().map(|blocks| &blocks.steps),
            Material::Circles => self.circles.get().map(|circles| &circles.steps),
            Material::Lines { .. } => self.lines.get().map(|lines| &lines.steps),
            Material::Fills { .. } | Material::FillFeatures => self.fills.get().map(|fills| &fills.steps),
            Material::Volumes => self.volumes.get().map(|volumes| &volumes.steps),
            Material::Network { .. } | Material::NetworkHeat => self.network.get().map(|network| &network.steps),
            Material::HeatBlur | Material::HeatLay => self.network.get().map(|network| &network.heat),
            Material::Flow => self.flow.get().map(|flow| &flow.steps),
            Material::Tiles3d { .. } | Material::TilePoints => self.tiles3d.get().map(|tiles| &tiles.steps),
            #[cfg(not(feature = "webgl"))]
            Material::Splats => self.kernels.get().map(|kernels| &kernels.steps),
            #[cfg(not(feature = "webgl"))]
            Material::SplatsAlone => self.kernels.get().map(|kernels| &kernels.alone),
            #[cfg(not(feature = "webgl"))]
            Material::SplatsCompose => self.kernels.get().map(|kernels| &kernels.laid),
            #[cfg(feature = "webgl")]
            Material::Splats | Material::SplatsAlone | Material::SplatsCompose => None,
            Material::Symbols { .. } => self.symbols.get().map(|symbols| &symbols.steps),
            Material::Points { .. } => self.points.get().map(|points| &points.steps),
            Material::Edl => self.points.get().map(|points| &points.edl),
            Material::DepthCopy => self.depth_copy.get().map(|copy| &copy.steps),
            Material::Models { .. } => self.models.get().map(|models| &models.steps),
            Material::Ground { .. } => self.ground.get().map(|ground| &ground.steps),
            Material::Space | Material::Atmosphere | Material::Globe => {
                self.backdrop.get().map(|backdrop| &backdrop.of(material).0)
            }
            Material::VectorPixels { .. } => self.vector_pixels.get(),
            Material::VectorGround => self.vector_ground.get(),
            Material::RasterMask { .. } => self.raster_mask.get(),
            Material::Shade => self.shade.get().map(|shade| &shade.steps),
            _ => self.tiles.get(),
        };

        steps.map_or(&[], |steps| steps.get(material, pass, clipped))
    }
}

/// Encodes `list` into `pass`, one of the frame's passes taking part in `at` (`isard_core::draw::graph`)
pub fn encode(pass: &mut wgpu::RenderPass<'_>, list: (&DrawList, &dyn Resources), at: Pass, encode: &Encode) {
    encode_part(pass, list, 0..list.0.count(), at, encode);
}

/// Encodes the draws `part` of `list` (`DrawList::count` before and after them) into `pass`, one of the frame's
/// passes taking part in `at`: the view's group of `encode`, then each run of one material with its pipelines, each
/// draw with its mesh, its groups and its spans (of indices, or of instances bound from the first: the WebGL2 fallback
/// has no first instance). A group is not bound again while it stays the same under one pipeline (the tiles of a
/// vector style share their sublayer's). A step's stencil is the caller's to prepare (`FramePass`): a clear one before
/// a count (`Stencil::Count`), the run's reference for `Stencil::Once`, the layer's own for `Stencil::Level` (each
/// draw then setting its reference, `Draw::reference`)
pub fn encode_part(
    pass: &mut wgpu::RenderPass<'_>,
    (list, resources): (&DrawList, &dyn Resources),
    part: Range<usize>,
    at: Pass,
    encode: &Encode,
) {
    if !list.draws_in(at) || part.is_empty() {
        return;
    }
    let objects = encode.shared.memory.objects();

    for (material, draws) in list.runs_in(part) {
        // The view at 0 and the draw's groups after it; a material reading none, its groups from 0 (`Material::view`)
        let first = u32::from(material.view());

        if material.view() {
            pass.set_bind_group(0, encode.view_group, &[]);
        }
        // A 3D tile's level: each draw's reference
        let leveled = material.steps(at).iter().any(|step| {
            matches!(
                step.stencil,
                draw::material::Stencil::Level
                    | draw::material::Stencil::Leveled
                    | draw::material::Stencil::Mark
                    | draw::material::Stencil::Marked
                    | draw::material::Stencil::MaskJoin
                    | draw::material::Stencil::MaskCleared
            )
        });

        let custom = match material {
            Material::Custom(id) => encode.shared.custom_steps(id, at, encode.clipped),
            _ => Vec::new(),
        };
        let pipelines = match material {
            Material::Custom(_) => custom.as_slice(),
            _ => encode.shared.materials.steps(material, at, encode.clipped),
        };

        for pipeline in pipelines {
            let mut bound: [Option<(wgpu::BindGroup, Option<u32>)>; 3] = [None, None, None];

            pass.set_pipeline(pipeline);
            for draw in draws {
                let (Some(mesh), Some(groups)) = (resources.mesh(draw), resources.groups(draw, encode.shared)) else {
                    continue;
                };
                let vertices = mesh.vertices.map(|v| objects.buffer(v));

                if leveled {
                    pass.set_stencil_reference(u32::from(draw.reference));
                }

                for ((index, group), last) in (first..).zip(groups).zip(&mut bound) {
                    let Some((group, offset)) = group else {
                        continue;
                    };

                    if last.as_ref().is_none_or(|(g, o)| *g != group || *o != offset) {
                        pass.set_bind_group(index, &group, offset.as_slice());
                        *last = Some((group, offset));
                    }
                }
                if let Some(indices) = mesh.indices {
                    // The instances of a second buffer bound from the draw's first (the WebGL2 fallback has no first
                    // instance), else the draw's own
                    let instances = match mesh.instances {
                        Some(buffer) => {
                            let stride = u64::from(material.vertices().buffers[1].stride);

                            pass.set_vertex_buffer(
                                1,
                                objects
                                    .buffer(buffer)
                                    .slice(u64::from(draw.instances.0) * stride..u64::from(draw.instances.1) * stride),
                            );
                            0..draw.instances.1 - draw.instances.0
                        }
                        None => draw.instances.0..draw.instances.1,
                    };

                    if let Some(vertices) = vertices {
                        pass.set_vertex_buffer(0, vertices.slice(..));
                    }
                    // The last buffer whole (a model's features or skin, a 3D tile's features)
                    if let Some(more) = mesh.more {
                        let slot = material.vertices().buffers.len().saturating_sub(1) as u32;

                        pass.set_vertex_buffer(slot, objects.buffer(more).slice(..));
                    }

                    let format = if mesh.short {
                        wgpu::IndexFormat::Uint16
                    } else {
                        wgpu::IndexFormat::Uint32
                    };

                    pass.set_index_buffer(objects.buffer(indices).slice(..), format);
                    for span in list.spans(draw) {
                        pass.draw_indexed(span.first..span.end, 0, instances.clone());
                    }
                } else {
                    // The instances from the span's first, a second buffer's too (a line's pieces in space, their
                    // heights); none for a triangle over the screen
                    let buffers = material.vertices().buffers;
                    let stride = |k: usize| buffers.get(k).map_or(0, |b| u64::from(b.stride));
                    let second = mesh.instances.map(|b| objects.buffer(b));

                    for span in list.spans(draw) {
                        let (first, end) = (u64::from(span.first), u64::from(span.end));

                        if let Some(vertices) = vertices {
                            pass.set_vertex_buffer(0, vertices.slice(first * stride(0)..end * stride(0)));
                        }
                        if let Some(second) = second {
                            pass.set_vertex_buffer(1, second.slice(first * stride(1)..end * stride(1)));
                        }
                        pass.draw(span.vertices.0..span.vertices.1, 0..span.end - span.first);
                    }
                }
            }
        }
    }
}
