//! Shader layers: geometry the page gives (its vertices' attributes, indices) drawn with its own WGSL among the layers,
//! through the engine's pipelines, with the frame's depth and antialiasing, picked as the other layers; a solid one
//! drawn into the scene's depth too: it casts the sun's shadows and hides the labels behind it. A custom layer draws
//! with the page's own `GPUDevice`; this one hands the engine the shader and the buffers instead.
//!
//! The layer is the scene's (`isard_layers::custom::CustomLayer`), its material the core's (`isard_graphic_engine::renderer::custom`),
//! as a native host's: the same WGSL drawn by any backend. This module is its page's API.
//!
//! The page's WGSL defines `@vertex fn vertex(v: Vertex) -> …` and `@fragment fn fragment(…) -> @location(0) vec4f`.
//! Before it come the view's WGSL (`view.wgsl`), `struct Vertex` (the attributes in the order given, at locations 0
//! and up, then `vertex_index` and `instance_index`), the engine's uniforms (`isard`: the matrix from the frame at
//! the layer's anchor, in metres east, north, up, to the view's local frame, made in f64 relative to the camera; the
//! canvas, the time, the pixel ratio, the zoom), `isard_clip(p)` (through the view drawn: the camera's, the sun's, a
//! probe's), `isard_color(color, feature)` (the color, or in the picking pass the feature's), and the page's uniforms
//! and textures (`isard_graphic_engine::shaders::inputs`).

use crate::engine::Engine;
use crate::layer::{Frame, Layer};
use glam::DVec3;
use isard_engine::map::LayerSlots;
use isard_graphic_engine::renderer::custom::{CustomBlend, CustomMaterial, CustomTopology};
use isard_layers::custom::CustomLayer;
use isard_rhi::memory::{ArrayFormat, Gpu};
use wasm_bindgen::prelude::*;

/// The topology by its name
fn topology(name: &str) -> Result<CustomTopology, String> {
    match name {
        "triangles" => Ok(CustomTopology::Triangles),
        "triangle-strip" => Ok(CustomTopology::TriangleStrip),
        "lines" => Ok(CustomTopology::Lines),
        "line-strip" => Ok(CustomTopology::LineStrip),
        "points" => Ok(CustomTopology::Points),
        _ => Err(format!(
            "shader layer: unknown topology {name:?} (triangles, triangle-strip, lines, line-strip, points)"
        )),
    }
}

/// The blending by its name
fn blend(name: &str) -> Result<CustomBlend, String> {
    match name {
        "alpha" => Ok(CustomBlend::Alpha),
        "additive" => Ok(CustomBlend::Additive),
        "opaque" => Ok(CustomBlend::Opaque),
        _ => Err(format!(
            "shader layer: unknown blend {name:?} (alpha, additive, opaque)"
        )),
    }
}

/// A custom layer of the scene's (`isard_layers::custom`: an application's own WGSL, any backend's), drawn from its list
impl Layer for CustomLayer {
    fn prepare(&mut self, frame: &Frame) -> bool {
        isard_map::map::layer::Layer::update(self, &frame.scene(), &frame.loading())
    }

    fn draws(
        &self,
    ) -> Option<(
        &isard_graphic_engine::renderer::draw::DrawList,
        &dyn isard_graphic_engine::renderer::draw::Resources,
    )> {
        isard_map::map::layer::Layer::list(self)
    }

    fn scene_draws(
        &self,
    ) -> Option<(
        &isard_graphic_engine::renderer::draw::DrawList,
        &dyn isard_graphic_engine::renderer::draw::Resources,
    )> {
        isard_map::map::layer::Layer::list(self)
    }
}

#[wasm_bindgen]
impl Engine {
    /// Shader layer drawing the page's geometry with `code` (WGSL defining `vertex` and `fragment`, see
    /// `render::layers::shader`); `names` and `types`: its uniforms, read as `u.<name>`; anchored at `lon`, `lat`,
    /// `altitude`; `topology`: triangles, triangle-strip, lines, line-strip, points; `blend`: alpha, additive,
    /// opaque; `solid`: drawn into the frame's depth and the scene's. Compilation errors are reported in the console
    /// when the layer is first drawn
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) on a uniform's name or type WGSL does not take, an unknown topology or blend
    #[wasm_bindgen(js_name = addShaderLayer)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn add_shader_layer(
        &mut self,
        code: &str,
        names: Vec<String>,
        types: Vec<String>,
        lon: f64,
        lat: f64,
        altitude: f64,
        topology_name: &str,
        blend_name: &str,
        solid: bool,
        cull: bool,
        pickable: bool,
    ) -> Result<u32, crate::host::Error> {
        let material = CustomMaterial {
            code: code.to_owned(),
            uniforms: names.into_iter().zip(types).collect(),
            textures: Vec::new(),
            attributes: Vec::new(),
            topology: topology(topology_name)?,
            blend: blend(blend_name)?,
            solid,
            cull,
            pickable,
        };

        let id = self
            .add_wgsl_layer(material, DVec3::new(lon, lat, altitude))
            .map_err(|error| format!("shader layer: {error}"))?;

        Ok(id)
    }

    /// Creates or replaces attribute `name` of a shader layer: `size` numbers (1 to 4) a vertex, or an instance
    /// (`instanced`)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) on a name WGSL does not take, a size out of 1 to 4, or more attributes than a layer takes
    #[wasm_bindgen(js_name = setShaderAttribute)]
    pub fn set_shader_attribute(
        &mut self,
        id: u32,
        name: &str,
        data: &[f32],
        size: u32,
        instanced: bool,
    ) -> Result<(), crate::host::Error> {
        if let Some((layer, gpu)) = self.wgsl_layer_mut(id) {
            let size = u8::try_from(size).unwrap_or(u8::MAX);

            layer
                .draws
                .set_attribute(gpu, name, data, (size, instanced))
                .map_err(|error| format!("shader layer: {error}"))?;
        }

        Ok(())
    }

    /// The indices of a shader layer's vertices; undefined: drawn in their order
    #[wasm_bindgen(js_name = setShaderIndices)]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "a wasm-bindgen export: its array handed over"
    )]
    pub fn set_shader_indices(&mut self, id: u32, indices: Option<Box<[u32]>>) {
        if let Some((layer, gpu)) = self.wgsl_layer_mut(id) {
            layer.draws.set_indices(gpu, indices.as_deref());
        }
    }

    /// The vertices and instances a shader layer draws (undefined: as many as its attributes hold, one instance)
    #[wasm_bindgen(js_name = setShaderCounts)]
    pub fn set_shader_counts(&mut self, id: u32, vertices: Option<u32>, instances: Option<u32>) {
        if let Some((layer, _)) = self.wgsl_layer_mut(id) {
            layer.draws.set_counts(vertices, instances);
        }
    }

    /// Moves a shader layer's anchor (degrees, metres above the ellipsoid)
    #[wasm_bindgen(js_name = setShaderAnchor)]
    pub fn set_shader_anchor(&mut self, id: u32, lon: f64, lat: f64, altitude: f64) {
        if let Some((layer, _)) = self.wgsl_layer_mut(id) {
            layer.anchor = DVec3::new(lon, lat, altitude);
        }
    }

    /// Shows or hides a shader layer (kept, with its buffers, uniforms and textures)
    #[wasm_bindgen(js_name = setShaderVisible)]
    pub fn set_shader_visible(&mut self, id: u32, visible: bool) {
        if let Some((layer, _)) = self.wgsl_layer_mut(id) {
            layer.draws.visible = visible;
        }
    }

    /// A uniform of a shader layer's code, as numbers (column major for a matrix)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when no uniform `name` was declared, or for a count of numbers not its type's
    #[wasm_bindgen(js_name = setShaderUniform)]
    pub fn set_shader_uniform(&mut self, id: u32, name: &str, values: &[f64]) -> Result<(), crate::host::Error> {
        if let Some((layer, gpu)) = self.wgsl_layer_mut(id) {
            layer
                .draws
                .set_uniform(gpu, name, values)
                .map_err(|error| format!("shader layer: {error}"))?;
        }

        Ok(())
    }

    /// Creates the texture `name` of a shader layer, as `setGroundTexture`
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) on an unknown `format`, a size of 0, `data` shorter than the texels, a name WGSL does not
    /// take, or more textures than the layer takes
    #[wasm_bindgen(js_name = setShaderTexture)]
    #[expect(
        clippy::too_many_arguments,
        clippy::needless_pass_by_value,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API, handed over"
    )]
    pub fn set_shader_texture(
        &mut self,
        id: u32,
        name: &str,
        format: &str,
        width: u32,
        height: u32,
        depth: u32,
        data: Option<Box<[u8]>>,
    ) -> Result<(), crate::host::Error> {
        let texels = ArrayFormat::named(format).ok_or_else(|| {
            let names: Vec<&str> = ArrayFormat::NAMED.iter().map(|(name, _)| *name).collect();

            format!(
                "shader layer: texture {name}: unknown format {format:?} ({})",
                names.join(", ")
            )
        })?;

        if let Some((layer, gpu)) = self.wgsl_layer_mut(id) {
            layer
                .draws
                .set_texture(gpu, name, texels, (width, height, depth), data.as_deref())
                .map_err(|error| format!("shader layer: {error}"))?;
        }

        Ok(())
    }

    /// Replaces a region of a shader layer's texture (one layer of a 2D array)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when there is no texture `name`, or when the region is out of its bounds or `data` holds
    /// too few bytes
    #[wasm_bindgen(js_name = updateShaderTexture)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn update_shader_texture(
        &mut self,
        id: u32,
        name: &str,
        x: u32,
        y: u32,
        layer: u32,
        width: u32,
        height: u32,
        data: &[u8],
    ) -> Result<(), crate::host::Error> {
        if let Some((shader, gpu)) = self.wgsl_layer_mut(id) {
            shader
                .draws
                .update_texture(gpu, name, ((x, y), (width, height), layer), data)
                .map_err(|error| format!("shader layer: {error}"))?;
        }

        Ok(())
    }
}

/// The custom layers of a host in Rust (a native app): an application's own WGSL drawn as any layer
/// (`isard_graphic_engine::renderer::custom`), the page's shader layers the same
impl Engine {
    /// A custom layer of `material` at `anchor` (longitude, latitude in degrees, altitude in metres above the
    /// ellipsoid); its id. Its attributes, indices and uniforms given through `wgsl_layer_mut`
    ///
    /// # Errors
    ///
    /// Its material not well described (`custom::intern`)
    pub fn add_wgsl_layer(&mut self, material: CustomMaterial, anchor: DVec3) -> Result<u32, String> {
        let layer = CustomLayer::new(&self.shared.memory, material, anchor)?;

        Ok(self.add_layer(Box::new(layer)))
    }

    /// The custom layer of this id, with the GPU's memory its buffers are written into
    pub fn wgsl_layer_mut(&mut self, id: u32) -> Option<(&mut CustomLayer, &dyn Gpu)> {
        let layer = self.map.map.layers.scene_layer_mut::<CustomLayer>(id)?;

        Some((layer, &self.shared.memory))
    }
}
