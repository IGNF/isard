//! The GL state: what every layer starts from, the lights' blending, the state set back after the page drew, and the
//! depth state of a pass set back when it ends

use glow::HasContext;

/// Sets the state every layer starts from (`Layer`): blending on (straight alpha), back faces culled (clockwise front
/// faces), no depth or stencil test, depth and stencil written (`LEQUAL` when tested), every color channel written, no
/// scissor.
/// The frame and the picking pass start from it whatever was left before
pub fn reset_state(gl: &glow::Context) {
    // SAFETY: state changes on a live context
    unsafe {
        gl.enable(glow::BLEND);
        gl.blend_func_separate(
            glow::SRC_ALPHA,
            glow::ONE_MINUS_SRC_ALPHA,
            glow::ONE,
            glow::ONE_MINUS_SRC_ALPHA,
        );
        gl.enable(glow::CULL_FACE);
        gl.front_face(glow::CW);
        gl.disable(glow::DEPTH_TEST);
        gl.depth_func(glow::LEQUAL);
        gl.depth_mask(true);
        gl.disable(glow::STENCIL_TEST);
        gl.stencil_mask(0xff);
        gl.disable(glow::SCISSOR_TEST);
        gl.color_mask(true, true, true, true);
    }
}

/// The state of the lights added at night (`Layer::draw_lights`): additive blending, depth tested but not written
/// against the frame's depth, the surfaces a hair nearer than those they light (the same blocks drawn again), both
/// faces (walls wind as their rings do). Undone by `end_lights`
pub fn begin_lights(gl: &glow::Context) {
    // SAFETY: state changes on a live context, set back by `end_lights`
    unsafe {
        gl.disable(glow::CULL_FACE);
        gl.enable(glow::BLEND);
        gl.blend_func(glow::ONE, glow::ONE);
        gl.enable(glow::DEPTH_TEST);
        gl.depth_func(glow::LEQUAL);
        gl.depth_mask(false);
        gl.enable(glow::POLYGON_OFFSET_FILL);
        gl.polygon_offset(-1.0, -1.0);
    }
}

/// The lights added on the very surfaces drawn before them (the blocks drawn again by their vertex shader, its
/// position `invariant`): only where those won the depth test (`EQUAL`, no offset), not on a wall a hair behind
/// another (the parts of a monument inside one another, whose light came and went as the view moved). Within
/// `begin_lights`; `lights_over` sets its test back
pub fn lights_on_drawn(gl: &glow::Context) {
    // SAFETY: state changes on a live context
    unsafe {
        gl.disable(glow::POLYGON_OFFSET_FILL);
        gl.depth_func(glow::EQUAL);
    }
}

/// Sets back `begin_lights`' test after `lights_on_drawn`: a hair nearer than the surfaces they light, or equal
pub fn lights_over(gl: &glow::Context) {
    // SAFETY: state changes on a live context
    unsafe {
        gl.enable(glow::POLYGON_OFFSET_FILL);
        gl.depth_func(glow::LEQUAL);
    }
}

/// Sets back what `begin_lights` changed (`reset_state`, and no polygon offset)
pub fn end_lights(gl: &glow::Context) {
    // SAFETY: state changes on a live context
    unsafe { gl.disable(glow::POLYGON_OFFSET_FILL) };
    reset_state(gl);
}

/// Sets back what the page's own drawing (custom layers) may have changed besides `reset_state`'s state: the canvas
/// bound with its viewport, no program, vertex array nor buffers bound, texture unit 0, the default blending equation,
/// culling and stencil operations, no polygon offset nor coverage, the full depth range, the default pixel storage of
/// uploads; then `reset_state`. The engine binds its own programs, arrays and textures before each draw
pub fn reset_after_page(gl: &glow::Context, width: i32, height: i32) {
    // SAFETY: state changes on a live context
    unsafe {
        gl.bind_framebuffer(glow::FRAMEBUFFER, None);
        gl.viewport(0, 0, width, height);
        gl.use_program(None);
        gl.bind_vertex_array(None);
        gl.bind_buffer(glow::ARRAY_BUFFER, None);
        gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, None);
        gl.bind_buffer(glow::PIXEL_UNPACK_BUFFER, None);
        gl.active_texture(glow::TEXTURE0);
        gl.blend_equation(glow::FUNC_ADD);
        gl.cull_face(glow::BACK);
        gl.stencil_func(glow::ALWAYS, 0, 0xff);
        gl.stencil_op(glow::KEEP, glow::KEEP, glow::KEEP);
        for capability in [
            glow::POLYGON_OFFSET_FILL,
            glow::SAMPLE_ALPHA_TO_COVERAGE,
            glow::RASTERIZER_DISCARD,
        ] {
            gl.disable(capability);
        }
        gl.depth_range(0.0, 1.0);

        for (parameter, value) in [
            (glow::UNPACK_ALIGNMENT, 4),
            (glow::PACK_ALIGNMENT, 4),
            // UNPACK_FLIP_Y_WEBGL, UNPACK_PREMULTIPLY_ALPHA_WEBGL (WebGL's own, not in glow)
            (0x9240, 0),
            (0x9241, 0),
            (glow::UNPACK_ROW_LENGTH, 0),
            (glow::UNPACK_SKIP_ROWS, 0),
            (glow::UNPACK_SKIP_PIXELS, 0),
        ] {
            gl.pixel_store_i32(parameter, value);
        }
    }
    reset_state(gl);
}

/// The depth state of a layer while it draws, set back to `reset_state`'s when dropped (culling on, no depth test,
/// depth written). Culling is off but for the flat ground: quads built on screen face either way, and blocks are seen
/// from inside
#[must_use = "the state is set back when the guard is dropped"]
pub struct DepthState<'a>(&'a glow::Context);

impl<'a> DepthState<'a> {
    /// Drawn over the ground: in relief, tested against the ground's depth (`LEQUAL`, the hills hide what lies behind
    /// them) and not written; flat, no test
    pub fn over_ground(gl: &'a glow::Context, relief: bool) -> Self {
        if relief {
            return Self::occluded(gl);
        }
        // SAFETY: state changes on a live context, set back by `drop`
        unsafe {
            gl.disable(glow::CULL_FACE);
        }

        Self(gl)
    }

    /// Drawn on the ground behind what stands before it: tested against the depth drawn (`LEQUAL`) and not written. In
    /// relief, the ground's and the solids' (the hills and the buildings hide what lies behind them); flat, the ground
    /// writes none: the solids' drawn before (the buildings, the trees, the models), as Mapbox GL's buildings hide its
    /// lines and circles
    pub fn occluded(gl: &'a glow::Context) -> Self {
        // SAFETY: state changes on a live context, set back by `drop`
        unsafe {
            gl.disable(glow::CULL_FACE);
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LEQUAL);
            gl.depth_mask(false);
        }

        Self(gl)
    }

    /// The ground drawn again (`RasterPass::redraw`): in relief as `over_ground`, both faces (the skirts hang either
    /// side); flat, as the frame starts (the far side of the globe culled)
    pub fn ground(gl: &'a glow::Context, relief: bool) -> Self {
        if relief {
            return Self::over_ground(gl, true);
        }

        Self(gl)
    }

    /// Solid: tested (`LEQUAL`) and written, the blocks of an extrusion layer hiding one another
    pub fn solid(gl: &'a glow::Context) -> Self {
        // SAFETY: state changes on a live context, set back by `drop`
        unsafe {
            gl.disable(glow::CULL_FACE);
            gl.enable(glow::DEPTH_TEST);
            gl.depth_func(glow::LEQUAL);
            gl.depth_mask(true);
        }

        Self(gl)
    }
}

impl Drop for DepthState<'_> {
    fn drop(&mut self) {
        let gl = self.0;

        // SAFETY: state changes on a live context
        unsafe {
            gl.enable(glow::CULL_FACE);
            gl.disable(glow::DEPTH_TEST);
            gl.depth_func(glow::LEQUAL);
            gl.depth_mask(true);
        }
    }
}
