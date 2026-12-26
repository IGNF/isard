//! The application's ground layers on the page: its WGSL `ground(offset)` run over the ground's own tiles
//! (`isard_layers::relief::ground_layer`), made and fed by these exports.

use crate::engine::Engine;
use glam::DVec2;
use isard_layers::relief::ground_layer::GroundLayer;
use isard_rhi::memory::ArrayFormat;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
impl Engine {
    /// Ground layer running `code` (WGSL defining `fn ground(offset: vec2f) -> vec4f`, see `relief`) over the
    /// ground; `names` and `types`: its uniforms (`f32`, `vec2f`, `vec4<u32>`, `mat4x4f`…), read as `u.<name>`;
    /// `anchor`: Mercator point the offsets are taken from; bounds: Mercator box it shows in. Compilation errors are
    /// reported in the console when the layer is first drawn
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) on a uniform's name or type WGSL does not take
    #[wasm_bindgen(js_name = addGround)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn add_ground(
        &mut self,
        code: &str,
        names: Vec<String>,
        types: Vec<String>,
        anchor_x: f64,
        anchor_y: f64,
        min_x: f64,
        min_y: f64,
        max_x: f64,
        max_y: f64,
    ) -> Result<u32, crate::host::Error> {
        let uniforms: Vec<(String, String)> = names.into_iter().zip(types).collect();
        let layer = GroundLayer::new(
            &*self.shared.memory,
            (code, &uniforms),
            self.map_view.layered.map.nav.camera.body.circumference(),
            DVec2::new(anchor_x, anchor_y),
            (DVec2::new(min_x, min_y), DVec2::new(max_x, max_y)),
        )
        .map_err(|error| format!("ground layer: {error}"))?;

        Ok(self.add_layer(Box::new(layer)))
    }

    /// Moves the Mercator box (0-1) a ground layer shows in
    #[wasm_bindgen(js_name = setGroundBounds)]
    pub fn set_ground_bounds(&mut self, id: u32, min_x: f64, min_y: f64, max_x: f64, max_y: f64) {
        if let Some(layer) = self.layer_mut::<GroundLayer>(id) {
            layer.bounds = (DVec2::new(min_x, min_y), DVec2::new(max_x, max_y));
        }
    }

    /// Shows or hides a ground layer (kept, with its uniforms and textures)
    #[wasm_bindgen(js_name = setGroundVisible)]
    pub fn set_ground_visible(&mut self, id: u32, visible: bool) {
        if let Some(layer) = self.layer_mut::<GroundLayer>(id) {
            layer.draws.visible = visible;
        }
    }

    /// A uniform of a ground layer's code, as numbers (column major for a matrix)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when no uniform `name` was declared, or for a count of numbers not its type's
    #[wasm_bindgen(js_name = setGroundUniform)]
    pub fn set_ground_uniform(&mut self, id: u32, name: &str, values: &[f64]) -> Result<(), crate::host::Error> {
        let memory = self.shared.memory.clone();

        if let Some(layer) = self.layer_mut::<GroundLayer>(id) {
            layer
                .draws
                .set_uniform(&*memory, name, values)
                .map_err(|error| format!("ground layer: {error}"))?;
        }

        Ok(())
    }

    /// Creates the texture `name` of a ground layer (`format`: r8, r8ui, r16ui, r16i, r32ui, r32f, rg16ui, rg32f,
    /// rgba8, rgba8ui, rgba16ui, rgba32f; `depth` 0 for 2D, else a 2D array of that many layers); `data`: its texels
    /// as bytes, or undefined for an empty texture
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) on an unknown `format`, a size of 0, `data` shorter than the texels, a name WGSL does not
    /// take, or more textures than the layer takes
    #[wasm_bindgen(js_name = setGroundTexture)]
    #[expect(
        clippy::too_many_arguments,
        clippy::needless_pass_by_value,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API, handed over"
    )]
    pub fn set_ground_texture(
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
                "ground layer: texture {name}: unknown format {format:?} ({})",
                names.join(", ")
            )
        })?;
        let memory = self.shared.memory.clone();

        if let Some(layer) = self.layer_mut::<GroundLayer>(id) {
            layer
                .draws
                .set_texture(&*memory, name, texels, (width, height, depth), data.as_deref())
                .map_err(|error| format!("ground layer: {error}"))?;
        }

        Ok(())
    }

    /// Replaces a region of a ground layer's texture (one layer of a 2D array)
    ///
    /// # Errors
    ///
    /// Throws (to JavaScript) when there is no texture `name`, or when the region is out of its bounds or `data` holds
    /// too few bytes
    #[wasm_bindgen(js_name = updateGroundTexture)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn update_ground_texture(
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
        let memory = self.shared.memory.clone();

        if let Some(ground) = self.layer_mut::<GroundLayer>(id) {
            ground
                .draws
                .update_texture(&*memory, name, ((x, y), (width, height), layer), data)
                .map_err(|error| format!("ground layer: {error}"))?;
        }

        Ok(())
    }
}
