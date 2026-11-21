//! The symbol layer on wgpu: its page API, the engine's glyph and icon atlases (images of the GPU's memory, written by
//! regions), and the placement of its labels over the frame's relief. The layer itself, without a GPU, is the scene's
//! (`isard_scene::cartography::symbols`), drawn from its list by `render::draw` (`Material::Symbols`, its pipelines
//! made from its description: `Pipelines`).

use crate::engine::Engine;
use crate::layer::{Frame, Layer};
use crate::render::Shared;
use crate::render::draw::steps::Steps;
use glam::DVec2;
use isard_core::cartography::symbols::{Relief, Scene, collision};
use isard_core::draw::gpu::{ArrayFormat, Gpu as _, Image, Object};
use isard_core::draw::{DrawList, Material};
use isard_core::style::stops_of;
pub use isard_scene::cartography::symbols::SymbolLayer as SceneSymbols;
use std::rc::Rc;
use wasm_bindgen::prelude::*;

/// Most pages of the glyph atlas (the least `MAX_ARRAY_TEXTURE_LAYERS` of WebGL2)
const MAX_PAGES: u32 = 256;

/// The symbols' materials: over everything, tested against the depth
const MATERIALS: [Material; 2] = [Material::Symbols { tested: false }, Material::Symbols { tested: true }];

/// Runs `place` on the scene of `camera` and `view` (the frame's, or those a placement over several frames started
/// with), over the frame's relief
fn with_scene<T>(
    frame: &Frame,
    (camera, view): (&isard_core::view::camera::Camera, &isard_core::view::camera::View),
    place: impl FnOnce(&Scene) -> T,
) -> T {
    let altitude = |m: DVec2| frame.relief.and_then(|(source, _)| source.altitude(m));
    let copies = view.copies();

    place(&Scene {
        camera,
        view,
        copies: &copies,
        relief: frame.relief.map(|(source, exaggeration)| Relief {
            altitude: &altitude,
            generation: source.generation(),
            exaggeration,
        }),
    })
}

/// The glyph atlas of an engine: signed distances, one byte per texel, in pages of one size (an array of the GPU's
/// memory)
pub struct GlyphAtlas {
    image: Image,
    /// Size of a page
    size: (u32, u32),
    /// Pages in use
    pages: u32,
}

impl GlyphAtlas {
    /// What a described group binds, and the size of a page
    pub fn bound(&self) -> (Object, (u32, u32)) {
        (self.image.object(), self.size)
    }
}

/// The icon atlas of an engine: RGBA, premultiplied (distance field icons: the distance in alpha), an image of the
/// GPU's memory
pub struct IconAtlas {
    image: Image,
    /// Its size, pixels
    size: (u32, u32),
}

impl IconAtlas {
    /// What a described group binds, and its size (pixels)
    pub fn bound(&self) -> (Object, (u32, u32)) {
        (self.image.object(), self.size)
    }
}

/// The pipelines of the symbol layers, made with the first: over the ground, or tested against its depth (in relief)
pub struct Pipelines {
    /// Group 2: the uniforms, the tables, the atlases
    pub layout: wgpu::BindGroupLayout,
    /// Group 3: the solid scene's depth from the camera (binding 1), and the group of an empty image without it
    pub scene_layout: wgpu::BindGroupLayout,
    pub no_scene: wgpu::BindGroup,
    pub(crate) steps: Steps,
}

impl Pipelines {
    fn new(device: &wgpu::Device, shared: &Shared) -> Self {
        let texture = |binding, filterable, view_dimension| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable },
                view_dimension,
                multisampled: false,
            },
            count: None,
        };
        let d2 = wgpu::TextureViewDimension::D2;
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("symbols"),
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
                texture(1, false, d2),
                texture(2, false, d2),
                texture(3, false, d2),
                texture(4, false, d2),
                texture(5, true, wgpu::TextureViewDimension::D2Array),
                texture(6, true, d2),
                wgpu::BindGroupLayoutEntry {
                    binding: 7,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let scene_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("symbols scene depth"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: d2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let pipeline_layout =
            shared.pipeline_layout(device, "symbols", &[&shared.overlay_layout, &layout, &scene_layout]);

        let no_scene = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("symbols, no scene depth"),
            layout: &scene_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&shared.empty_icons),
            }],
        });

        Self {
            steps: Steps::new(device, shared, pipeline_layout, ("symbols", &MATERIALS)),
            layout,
            scene_layout,
            no_scene,
        }
    }

    /// The pipelines of the engine's symbol layers, made with the first
    fn of(device: &wgpu::Device, shared: &Shared) -> Rc<Self> {
        shared
            .materials
            .symbols
            .get_or_init(|| Rc::new(Self::new(device, shared)))
            .clone()
    }
}

/// The scene's symbol layer (which it derefs to), its fading asking for frames
pub struct SymbolLayer {
    scene: SceneSymbols,
    redraw: Rc<dyn Fn()>,
}

impl std::ops::Deref for SymbolLayer {
    type Target = SceneSymbols;

    fn deref(&self) -> &SceneSymbols {
        &self.scene
    }
}

impl std::ops::DerefMut for SymbolLayer {
    fn deref_mut(&mut self) -> &mut SceneSymbols {
        &mut self.scene
    }
}

impl isard_engine::layer::LayerState for SymbolLayer {
    fn above_shadows(&self) -> bool {
        true
    }

    fn wants_scene_depth(&self) -> bool {
        self.scene.labels.style.occluded
    }

    fn commit_placement(&mut self) {
        self.scene.labels.commit();
    }

    fn forget_placement(&mut self) {
        self.scene.labels.forget_placement();
    }
}

impl Layer for SymbolLayer {
    fn place(&mut self, frame: &Frame, grid: &mut collision::Grid, full: bool) -> bool {
        let labels = &mut self.scene.labels;

        with_scene(frame, (frame.camera, frame.view), |scene| {
            labels.place(scene, grid, full)
        })
    }

    fn place_step(
        &mut self,
        frame: &Frame,
        at: (&isard_core::view::camera::Camera, &isard_core::view::camera::View),
        grid: &mut collision::Grid,
        stop: &mut dyn FnMut() -> bool,
    ) -> bool {
        let labels = &mut self.scene.labels;

        with_scene(frame, at, |scene| labels.place_step(scene, grid, stop))
    }

    fn prepare(&mut self, frame: &Frame) -> bool {
        if self.scene.prepare(&frame.scene(), crate::host::now()) {
            (self.redraw)();
        }

        false
    }

    fn draws(&self) -> Option<(&DrawList, &dyn crate::render::draw::Resources)> {
        Some((self.scene.list(), &self.scene))
    }

    fn scene_draws(&self) -> Option<(&DrawList, &dyn isard_core::draw::Resources)> {
        Some((self.scene.list(), &self.scene))
    }
}

/// The size of an atlas of `width` × `height`, if positive and within the GPU's largest texture (`most`)
fn atlas_size(width: i32, height: i32, most: u32) -> Option<(u32, u32)> {
    let side = |length: i32| {
        u32::try_from(length)
            .ok()
            .filter(|&length| length > 0 && length <= most)
    };

    Some((side(width)?, side(height)?))
}

/// Whether a region of `width` × `height` at (`x`, `y`) lies in an image of `size`
fn region_fits(x: i32, y: i32, width: i32, height: i32, size: (u32, u32)) -> bool {
    let inside =
        |at: i32, length: i32, size: u32| at >= 0 && length > 0 && i64::from(at) + i64::from(length) <= i64::from(size);

    inside(x, width, size.0) && inside(y, height, size.1)
}

/// Bytes of a region of `width` × `height` texels of `texel` bytes, if positive and not overflowing
fn region_bytes(width: i32, height: i32, texel: usize) -> Option<usize> {
    usize::try_from(width)
        .ok()?
        .checked_mul(usize::try_from(height).ok()?)?
        .checked_mul(texel)
}

#[wasm_bindgen]
impl Engine {
    /// An empty symbol layer
    ///
    /// # Errors
    ///
    /// Never in practice: its tables start empty
    #[wasm_bindgen(js_name = addSymbols)]
    pub fn add_symbols(&mut self) -> Result<u32, crate::host::Error> {
        // The symbols' pipelines made with the first layer drawing them
        Pipelines::of(&self.gpu.device, &self.shared);

        let layer = SymbolLayer {
            scene: SceneSymbols::new(&self.shared.memory)?,
            redraw: self.redraw.clone(),
        };

        Ok(self.add_layer(Box::new(layer)))
    }

    /// Labels of a symbol layer, shaped by the page: anchors (Mercator, interleaved), their texts' boxes (min x, min y,
    /// max x, max y, CSS pixels from the anchor), styles (37 floats each, see `LABEL_FLOATS`), glyph and icon quads
    /// (11 floats each, see `QUAD_FLOATS`) and the lines their curved texts follow (`paths`: for each label, its number
    /// of points, the index of its anchor among them, then the points, Mercator; 0, 0 and none for the others)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when the labels need a table past the GPU's largest texture; the layer then keeps its
    /// labels
    #[wasm_bindgen(js_name = setSymbols)]
    pub fn set_symbols(
        &mut self,
        id: u32,
        anchors: &[f64],
        boxes: &[f32],
        styles: &[f32],
        quads: &[f32],
        paths: &[f64],
    ) -> Result<(), crate::host::Error> {
        let shared = self.shared.clone();

        if let Some(layer) = self.layer_mut::<SymbolLayer>(id) {
            layer.set_labels(&shared.memory, (anchors, boxes, styles), quads, paths)?;
        }

        Ok(())
    }

    /// Layer-wide style of a symbol layer: size scale and opacity as zoom stops (four zooms then four values each),
    /// zoom range, visibility, hidden by the buildings
    #[wasm_bindgen(js_name = setSymbolLayer)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn set_symbol_layer(
        &mut self,
        id: u32,
        size: &[f32],
        opacity: &[f32],
        min_zoom: f64,
        max_zoom: f64,
        visible: bool,
        occluded: bool,
    ) {
        if let Some(layer) = self.layer_mut::<SymbolLayer>(id) {
            let style = &mut layer.labels.style;

            if let Some(size) = stops_of(size) {
                style.size = size;
            }
            if let Some(opacity) = stops_of(opacity) {
                style.opacity = opacity;
            }
            style.min_zoom = min_zoom;
            style.max_zoom = max_zoom;
            style.visible = visible;
            style.occluded = occluded;
        }
    }

    /// The glyph atlas shared by the symbol layers, one page: `width` × `height` bytes of signed distances
    /// (allocated again, filled with `data` if given)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) as `setGlyphPages` does
    #[wasm_bindgen(js_name = setGlyphAtlas)]
    pub fn set_glyph_atlas(
        &mut self,
        width: i32,
        height: i32,
        data: Option<Box<[u8]>>,
    ) -> Result<(), crate::host::Error> {
        self.set_glyph_pages(width, height, 1)?;
        if let Some(data) = data {
            self.update_glyph_page(0, 0, 0, width, height, &data);
        }

        Ok(())
    }

    /// The glyph atlas shared by the symbol layers, `pages` pages of `width` × `height` bytes of signed distances,
    /// allocated again and empty (`updateGlyphPage` fills them). A glyph on page `p` at row `v` has the atlas
    /// coordinate `v + p × height`
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `width` or `height` is not positive or past the GPU's largest texture, or `pages`
    /// is not 1 to 256
    #[wasm_bindgen(js_name = setGlyphPages)]
    pub fn set_glyph_pages(&mut self, width: i32, height: i32, pages: i32) -> Result<(), crate::host::Error> {
        let most = self.gpu.device.limits().max_texture_dimension_2d;
        let pages = u32::try_from(pages).unwrap_or(0);
        let Some(size) = atlas_size(width, height, most).filter(|_| (1..=MAX_PAGES).contains(&pages)) else {
            return Err("glyph atlas: a positive size and 1 to 256 pages expected".into());
        };

        let image = self.shared.memory.atlas(ArrayFormat::R8, size, Some(pages))?;

        self.glyphs = Some(GlyphAtlas { image, size, pages });

        Ok(())
    }

    /// The icon atlas shared by the symbol layers: `width` × `height` RGBA texels, premultiplied, allocated again
    /// and empty (`updateIconAtlas` fills it)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when `width` or `height` is not positive or past the GPU's largest texture
    #[wasm_bindgen(js_name = setIconAtlas)]
    pub fn set_icon_atlas(&mut self, width: i32, height: i32) -> Result<(), crate::host::Error> {
        let most = self.gpu.device.limits().max_texture_dimension_2d;
        let Some(size) = atlas_size(width, height, most) else {
            return Err("icon atlas: a positive size expected".into());
        };

        let image = self.shared.memory.atlas(ArrayFormat::Rgba8, size, None)?;

        self.icons = Some(IconAtlas { image, size });

        Ok(())
    }

    /// A region of the icon atlas: `width` × `height` RGBA texels (premultiplied) at (`x`, `y`)
    #[wasm_bindgen(js_name = updateIconAtlas)]
    pub fn update_icon_atlas(&mut self, x: i32, y: i32, width: i32, height: i32, data: &[u8]) {
        let Some(atlas) = &self.icons else {
            return;
        };
        let Some(len) = region_bytes(width, height, 4) else {
            return;
        };

        if data.len() >= len && region_fits(x, y, width, height, atlas.size) {
            self.shared.memory.write_region(
                &atlas.image,
                0,
                (x as u32, y as u32),
                (width as u32, height as u32),
                &data[..len],
            );
        }
    }

    /// A region of the first page of the glyph atlas: `width` × `height` bytes at (`x`, `y`)
    #[wasm_bindgen(js_name = updateGlyphAtlas)]
    pub fn update_glyph_atlas(&mut self, x: i32, y: i32, width: i32, height: i32, data: &[u8]) {
        self.update_glyph_page(0, x, y, width, height, data);
    }

    /// A region of a page of the glyph atlas: `width` × `height` bytes at (`x`, `y`) of the page
    #[wasm_bindgen(js_name = updateGlyphPage)]
    pub fn update_glyph_page(&mut self, page: i32, x: i32, y: i32, width: i32, height: i32, data: &[u8]) {
        let Some(atlas) = &self.glyphs else {
            return;
        };
        let Some(len) = region_bytes(width, height, 1) else {
            return;
        };
        let Ok(page) = u32::try_from(page) else {
            return;
        };

        if data.len() >= len && page < atlas.pages && region_fits(x, y, width, height, atlas.size) {
            self.shared.memory.write_region(
                &atlas.image,
                page,
                (x as u32, y as u32),
                (width as u32, height as u32),
                &data[..len],
            );
        }
    }
}
