//! Vector tiles drawn as geometry on wgpu: the scene's layer (`isard_scene::cartography::vectors`: its tiles, its sublayers, its
//! draw list) with the passes of its own the backend adds: the pixels' colors of its fills over the relief (each
//! pixel's ground point, then each tile's triangles of the varied sublayers, `offscreen`), the sorting of its lines by
//! their parts over the relief (`sort`, through WebGPU only), its fills into the features' ids the effects read.
//!
//! The pipelines are the engine's (`Pipelines`), shared by the layers: the tiles' draws are materials of the draw
//! lists (`Materials::tiles`), these the passes of their own. The JavaScript API is in `bindings`.

mod bindings;
#[cfg(not(feature = "webgl"))]
mod sort;

use crate::layer::{Encode, Frame, FramePass, Layer};
use crate::render::draw::groups::{self, Described};
use crate::render::draw::steps::{self, Steps};
use crate::render::draw::{self, Resources};
use crate::render::shaders::{self, Shader};
use crate::render::{PipelineParts, Shared};
use glam::DVec2;
use isard_core::cartography::vector_layer::Kind;
use isard_core::draw::material::PixelPart;
use isard_core::draw::{Blocks, DrawList, Group, Material, Pass};
use isard_engine::loading::Unloadable;
use isard_scene::cartography::vectors::{SLOT, TILE_BLOCKS, tile::Tile};
use std::rc::Rc;

/// The pixels' colors over the relief drawn off the frame, from the scene's stages (`Material::VectorGround`,
/// `Material::VectorPixels`): their materials
const PIXEL_MATERIALS: [Material; 3] = [
    Material::VectorPixels { part: PixelPart::Mark },
    Material::VectorPixels { part: PixelPart::Color },
    Material::VectorPixels {
        part: PixelPart::Inside,
    },
];
const GROUND_MATERIALS: [Material; 1] = [Material::VectorGround];

/// The layout of a vector tile layer's group (3): a sublayer's uniforms (dynamic offset), the icon atlas, the relief's
/// ground depth (`Frame::ground_depth`)
fn sublayer_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("vector sublayer"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 3,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2Array,
                    multisampled: false,
                },
                count: None,
            },
        ],
    })
}

/// The layout of a tile's group (3) in the pass of its pixels' colors: its uniforms, the ground points, its triangles
/// and each square's range of them
fn pixels_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let texture = |binding, sample_type| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };

    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("vector fill pixels"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            texture(1, wgpu::TextureSampleType::Uint),
            texture(2, wgpu::TextureSampleType::Uint),
            texture(3, wgpu::TextureSampleType::Uint),
        ],
    })
}

/// The layout of the ground points' group (1): their uniforms, the relief's depth
fn points_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("vector ground points"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
        ],
    })
}

/// The pipelines of the vector tile layers, made with the first: their draws' are materials of the draw lists
/// (`Materials::tiles`, made with them: blocks, fills, lines, glow, circles), these the passes of their own
pub struct Pipelines {
    /// Group 3: a sublayer's uniforms (dynamic offset), the icon atlas, the relief's ground depth
    layout: wgpu::BindGroupLayout,
    /// The fills on flat ground into the features' ids the effects read (`Layer::encode_ids`)
    fill_ids: wgpu::RenderPipeline,
    /// A tile's group (3) in the pass of the pixels' colors over the relief (`Material::VectorPixels`); the array bound
    /// while none is drawn
    pixels_layout: wgpu::BindGroupLayout,
    no_pixels: wgpu::TextureView,
    /// The group (1) of the ground point under each pixel (`Material::VectorGround`)
    points_layout: wgpu::BindGroupLayout,
    /// The parts of a tile's pieces over the relief, to sort them by (`sort`); through WebGPU only: the WebGL2
    /// fallback reads back on its main thread (frames of 7 to 17 ms as the tiles come), its lines drawn as they come
    #[cfg(not(feature = "webgl"))]
    parts: crate::render::layers::features::parts::PartsPipeline,
}

impl Pipelines {
    fn new(device: &wgpu::Device, shared: &Shared) -> Self {
        let layout = sublayer_layout(device);
        let pipeline_layout = shared.pipeline_layout(
            device,
            "vector tiles",
            &[&shared.overlay_layout, &shared.tile_features_layout, &layout],
        );
        let fill_attributes = steps::attributes(&Material::TileFills { volume: false }.vertices().buffers[0]);
        let fill_ids = crate::render::pipeline(
            device,
            &pipeline_layout,
            &shaders::module(device, &Shader::VectorFills),
            shared.target(),
            PipelineParts {
                label: "vector fill ids",
                vertex: "vertex",
                buffers: &[Some(steps::buffer(
                    &Material::TileFills { volume: false }.vertices().buffers[0],
                    &fill_attributes,
                ))],
                fragment: "fragment_ids",
                topology: wgpu::PrimitiveTopology::TriangleList,
                depth_stencil: crate::render::no_depth(),
                write_mask: wgpu::ColorWrites::ALL,
                pick: true,
            },
        );

        let pixels_layout = pixels_layout(device);
        let points_layout = points_layout(device);

        // The pixels' colors over the relief and the ground points: materials of the scene's stages
        shared.materials.vector_pixels.get_or_init(|| {
            Steps::new(
                device,
                shared,
                shared.pipeline_layout(
                    device,
                    "vector fill pixels",
                    &[&shared.overlay_layout, &shared.tile_features_layout, &pixels_layout],
                ),
                ("vector fill pixels", &PIXEL_MATERIALS),
            )
        });
        shared.materials.vector_ground.get_or_init(|| {
            Steps::new(
                device,
                shared,
                shared.pipeline_layout(device, "vector ground points", &[&points_layout]),
                ("vector ground points", &GROUND_MATERIALS),
            )
        });
        // The tiles' draws: materials of the draw lists, binding these groups
        shared.materials.tiles.get_or_init(|| {
            Steps::new(
                device,
                shared,
                pipeline_layout.clone(),
                ("vector tiles", &TILE_MATERIALS),
            )
        });

        Self {
            fill_ids,
            layout,
            pixels_layout,
            no_pixels: no_pixels(device),
            points_layout,
            #[cfg(not(feature = "webgl"))]
            parts: crate::render::layers::features::parts::PartsPipeline::new(
                device,
                &shaders::module(device, &Shader::VectorLines),
                &[Some(steps::buffer(
                    &LINES.vertices().buffers[0],
                    &steps::attributes(&LINES.vertices().buffers[0]),
                ))],
                &shared.overlay_layout,
            ),
        }
    }

    /// Its group (3)'s layout and the empty pixels' colors it binds without (`groups::vector_sublayers`)
    pub fn sublayers(&self) -> (&wgpu::BindGroupLayout, &wgpu::TextureView) {
        (&self.layout, &self.no_pixels)
    }

    /// The layout of a tile's group (3) in the pass of the pixels' colors (`groups::vector_pixels`)
    pub fn pixels_layout(&self) -> &wgpu::BindGroupLayout {
        &self.pixels_layout
    }

    /// The layout of the ground points' group (1) (`groups::vector_points`)
    pub fn points_layout(&self) -> &wgpu::BindGroupLayout {
        &self.points_layout
    }

    /// The pipelines of the engine's vector tile layers, made with the first
    fn of(device: &wgpu::Device, shared: &Shared) -> Rc<Self> {
        shared
            .vectors
            .get_or_init(|| Rc::new(Self::new(device, shared)))
            .clone()
    }
}

/// An empty array of pixels' colors (two layers, `MIN_LAYERS` of the scene's), bound while none is drawn
fn no_pixels(device: &wgpu::Device) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("vector fill pixels, none"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: crate::render::array_layers(2),
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        })
}

/// A layer of vector tiles drawn as geometry/// A layer of vector tiles drawn as geometry: the scene's (its tiles, sublayers and list: read and changed through it,
/// `Deref`), and the passes of its own on wgpu
pub struct VectorLayer {
    /// The scene's layer
    scene: isard_scene::cartography::vectors::VectorLayer,
    /// The engine's shared state: the GPU's memory its tiles are in, the groups made from their description
    shared: Rc<Shared>,
    pipelines: Rc<Pipelines>,
    /// A tile's pieces being sorted by their parts over the relief (`sort`)
    #[cfg(not(feature = "webgl"))]
    sorting: Option<sort::Sorting>,
}

impl std::ops::Deref for VectorLayer {
    type Target = isard_scene::cartography::vectors::VectorLayer;

    fn deref(&self) -> &Self::Target {
        &self.scene
    }
}

impl std::ops::DerefMut for VectorLayer {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.scene
    }
}

impl VectorLayer {
    /// An empty layer: no sublayer until `set_sublayers`, no tile until a tile comes
    pub fn new(device: &wgpu::Device, shared: &Rc<Shared>) -> Self {
        Self {
            scene: isard_scene::cartography::vectors::VectorLayer::new(&shared.memory),
            shared: shared.clone(),
            pipelines: Pipelines::of(device, shared),
            #[cfg(not(feature = "webgl"))]
            sorting: None,
        }
    }

    /// The wgpu group of `group` (`sublayer_bindings`), made by the memory (its pipelines made: the layer's)
    fn sublayer_group(&self, group: &Group) -> wgpu::BindGroup {
        groups::vector_sublayers(&self.shared, group).unwrap_or_else(|| unreachable!("the layer made its pipelines"))
    }

    #[cfg(not(feature = "webgl"))]
    /// Over the relief, sorts a tile's pieces by their parts (`sort`): the sorting under way taken in once read back,
    /// else one started for a tile whose lines show and whose relief changed since it was sorted; whether one is under
    /// way (a frame asked for)
    fn sort_pieces(&mut self, frame: &Frame) -> bool {
        let Some((source, _)) = frame.relief else {
            self.sorting = None;

            return false;
        };
        let generation = source.generation();

        if let Some(sorting) = &self.sorting {
            // The WebGL2 fallback maps its buffers when polled
            let _ = frame.device.poll(wgpu::PollType::Poll);
            if !sorting.finish(&self.shared.memory, self.scene.tiles.get_mut(sorting.key())) {
                return true;
            }
            self.sorting = None;
        }

        let next = self.scene.tiles.iter().find(|(_, _, t)| {
            t.shown.1 && t.pieces.size() > 0 && t.sorted.as_ref().is_none_or(|(at, _)| *at != generation)
        });

        self.sorting = next.and_then(|(key, _, tile)| {
            sort::Sorting::start(
                ((frame.device, frame.queue), &self.shared.memory),
                &self.pipelines.parts,
                (key, tile, &tile.overlay.group(&self.shared)),
                generation,
            )
        });

        self.sorting.is_some()
    }

    /// Draws the tiles of this frame with something of sublayer `s` to draw (`wants`), each with its groups bound for
    /// sublayer `s`'s slot (`outline`: its fills' outlines' slot), the view's too (the pass may have just begun)
    fn each_tile(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        (s, outline, view): (usize, bool, &wgpu::BindGroup),
        wants: impl Fn(&Tile) -> bool,
        mut draw: impl FnMut(&mut wgpu::RenderPass<'_>, &Tile),
    ) {
        let own = self.sublayer_bindings(2 * s + usize::from(outline));
        let feature_offset = s as u32 * SLOT as u32;

        pass.set_bind_group(0, view, &[]);
        pass.set_bind_group(3, &self.sublayer_group(&own), &[own.offset.unwrap_or(0)]);
        for tile in self.scene.tiles.values().filter(|t| wants(t)) {
            pass.set_bind_group(1, &tile.overlay.group(&self.shared), &[]);
            pass.set_bind_group(2, &self.features_group(tile, s), &[feature_offset]);
            draw(pass, tile);
        }
    }

    /// Records the fills of sublayer `s` on flat ground into the features' ids the effects read (`encode_ids`)
    fn record_fill_ids(&self, pass: &mut wgpu::RenderPass<'_>, s: usize, view: &wgpu::BindGroup) {
        let objects = self.shared.memory.objects();

        pass.set_pipeline(&self.pipelines.fill_ids);
        pass.set_stencil_reference(0);
        self.each_tile(
            pass,
            (s, false, view),
            |t| t.shown.0 && t.fill_ranges(s, false)[0].1 > t.fill_ranges(s, false)[0].0,
            |pass, tile| {
                let [(first, end), _] = tile.fill_ranges(s, false);

                pass.set_vertex_buffer(0, objects.buffer(&tile.fill_vertices).slice(..));
                pass.set_index_buffer(objects.buffer(&tile.fill_indices).slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(first..end, 0, 0..1);
            },
        );
    }

    /// The wgpu group (2) of `tile`'s features, at sublayer `s`'s slot, made from its description
    fn features_group(&self, tile: &Tile, s: usize) -> wgpu::BindGroup {
        groups::tile_features(&self.shared, &self.scene.features_group(tile, s))
    }

    /// Encodes part `part` (0: its own draws, 1: its outlines' or glow's) of sublayer `s` into the frame's pass, the
    /// stencil prepared for its material (`Stencil::Count`: cleared first; `Stencil::Once`: a reference of its own)
    fn encode_part(&self, frame: &mut FramePass<'_>, (s, part): (usize, usize), encode: &Encode) {
        let Some(range) = self
            .parts
            .get(s)
            .map(|parts| parts[part].clone())
            .filter(|r| !r.is_empty())
        else {
            return;
        };
        let reference = match self.scene.list.draws()[range.start].material {
            Material::TileFills { volume: true } => {
                frame.clear_stencil();
                0
            }
            // Each pixel blended once, across the tiles (the joins overlap, and the lines cut at a tile's edge meet
            // there)
            Material::TileLines { translucent: true } => frame.stencil_reference(),
            _ => 0,
        };
        let pass = frame.render();

        pass.set_stencil_reference(reference);
        draw::encode_part(pass, (&self.scene.list, &self.scene), range, Pass::Color, encode);
    }

    /// Encodes sublayer `s`'s draws into `pass`, one of the frame's passes taking part in `at` other than its colors
    /// (the lights, the picking): no stencil
    fn encode_in(&self, pass: &mut wgpu::RenderPass<'_>, s: usize, at: Pass, encode: &Encode) {
        if let Some([own, second]) = self.scene.parts.get(s) {
            draw::encode_part(pass, (&self.scene.list, &self.scene), own.start..second.end, at, encode);
        }
    }
}

/// A vector style's lines, as their parts are sorted by over the relief (`sort`: through WebGPU only)
#[cfg(not(feature = "webgl"))]
const LINES: Material = Material::TileLines { translucent: false };

/// The vector tiles' materials (`Materials::tiles`), their groups the tiles' (anchor, features, sublayer)
const TILE_MATERIALS: [Material; 8] = [
    TILE_BLOCKS,
    Material::Blocks {
        translucent: true,
        source: Blocks::Tiles,
    },
    Material::TileFills { volume: false },
    Material::TileFills { volume: true },
    Material::TileLines { translucent: false },
    Material::TileLines { translucent: true },
    Material::TileGlow,
    Material::TileCircles,
];

impl isard_engine::layer::LayerState for VectorLayer {
    fn drape(&self) -> Option<u32> {
        self.scene.drape.map(|d| d.raster)
    }

    fn held(&self) -> usize {
        self.scene.bytes()
    }

    fn unloadable(&self, _frame: u64, layer: usize, out: &mut Vec<Unloadable<(usize, usize)>>) {
        out.extend(
            self.scene
                .parked
                .iter()
                .map(|(&key, (tile, left))| (*left, tile.bytes(), (layer, key as usize))),
        );
    }

    fn unload(&mut self, tile: usize) {
        self.scene.parked.remove(&(tile as u32));
    }

    fn pickable(&self) -> bool {
        self.scene.draw
    }

    fn solid(&self) -> bool {
        self.scene.solid()
    }

    fn wants_ground_depth(&self, zoom: f64) -> bool {
        self.scene.wants_ground_depth(zoom)
    }

    fn pick_ground(&self, m: DVec2, zoom: f64) -> Option<u32> {
        self.scene.pick_ground(m, zoom)
    }
}

impl Layer for VectorLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        let scene = frame.scene();

        if !self.scene.prepare(&scene) {
            return false;
        }

        // Its fills of colors of their own over the relief wait for the relief's ground (a frame asked)
        let waits = !self.scene.varied.is_empty() && frame.ground_depth.is_none();
        // Through WebGPU, its lines over the relief sorted by their parts
        #[cfg(not(feature = "webgl"))]
        let sorting = self.sort_pieces(frame);
        #[cfg(feature = "webgl")]
        let sorting = false;

        self.scene.finish(&scene);

        waits || sorting
    }

    /// Its pixels' colors over the relief, off the frame before its own draws
    fn scene_stages(&self) -> Vec<(&DrawList, &dyn isard_core::draw::Resources)> {
        self.scene
            .stages()
            .into_iter()
            .map(|list| (list, &self.scene as &dyn isard_core::draw::Resources))
            .collect()
    }

    fn encode(&self, frame: &mut FramePass<'_>, encode: &Encode) {
        if !self.scene.draw {
            return;
        }

        for s in 0..self.scene.parts.len() {
            self.encode_part(frame, (s, 0), encode);
            self.encode_part(frame, (s, 1), encode);
        }
    }

    fn encode_lights(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode, _night: f32) {
        if !self.scene.draw {
            return;
        }

        // Its blocks' windows, its lit lines' glow
        for s in 0..self.scene.parts.len() {
            self.encode_in(pass, s, Pass::Lights, encode);
        }
    }

    /// Its blocks: their depth drawn from the list as is (`Layer::encode_depth`), their colors, lights and ids between
    /// its other sublayers
    fn draws(&self) -> Option<(&DrawList, &dyn Resources)> {
        Some((&self.scene.list, &self.scene))
    }

    /// Its fills too on flat ground, under their outlines: the picking tests them on the CPU (`pick_ground`), the
    /// effects read them. Over the relief, the shadow volume colors a pixel from whichever prism's face it meets first,
    /// a neighbour's at times: their ids would be as wrong, their outlines alone are drawn
    fn encode_ids(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        if self.scene.draw && !self.scene.relief {
            for (s, sublayer) in self.scene.sublayers.iter().enumerate() {
                if sublayer.kind == Kind::Fill
                    && self.scene.shows.get(s).is_some_and(|&(shows, _)| shows)
                    && self.has_fills(s)
                {
                    self.record_fill_ids(pass, s, encode.view_group);
                }
            }
        }
        self.encode_pick(pass, encode);
    }

    /// Its lines (a fill sublayer's outlines), circles and blocks; its fills are picked on the CPU (`pick_ground`)
    fn encode_pick(&self, pass: &mut wgpu::RenderPass<'_>, encode: &Encode) {
        if !self.scene.draw {
            return;
        }

        for s in 0..self.scene.parts.len() {
            self.encode_in(pass, s, Pass::Pick, encode);
        }
    }
}
