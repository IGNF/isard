//! A network's halo drawn at half the resolution of the canvas, then laid over the frame: wide, soft and drawn many
//! times over the same pixels (the streets add up into a heat map), it costs a quarter of the pixels so, and its blur
//! hides the coarser grid. The halos are blended over each other in a transparent target (premultiplied: the frame's
//! blending gives it), then laid once over the frame (`ONE, ONE_MINUS_SRC_ALPHA`): the same as drawn there directly

use crate::render::gl::{self, Objects, unit};
use glow::HasContext;

/// Laid over the frame: the target's premultiplied color, filtered
const FRAGMENT: &str = r"#version 300 es
precision highp float;
uniform sampler2D u_halo;
in vec2 v_ndc;
out vec4 color;
void main() {
  color = texture(u_halo, v_ndc * 0.5 + 0.5);
}";

/// The target of the halo and the program laying it over the frame
pub(super) struct HalfHalo {
    program: glow::Program,
    framebuffer: glow::Framebuffer,
    color: glow::Texture,
    /// Size of the target, device pixels (half the canvas's, rounded up); none before the first `begin`
    size: (i32, i32),
}

impl HalfHalo {
    /// The program, the framebuffer and its texture (its storage made at the first `begin`)
    pub(super) fn new(gl: &glow::Context) -> Result<Self, String> {
        let mut objects = Objects::new(gl);
        let program = objects.program(gl::FULL_SCREEN_VERTEX, FRAGMENT)?;
        let framebuffer = objects.framebuffer()?;
        let color = objects.texture()?;

        objects.keep();

        // SAFETY: a uniform of the program just linked
        unsafe {
            let halo = gl.get_uniform_location(program, "u_halo");

            gl::sampler_units(gl, program, &[(halo.as_ref(), unit::OWN[0])]);
        }

        Ok(Self {
            program,
            framebuffer,
            color,
            size: (0, 0),
        })
    }

    /// Binds the target, cleared to transparent, at half the canvas's `size` (device pixels; its texture made again
    /// when that changed), the viewport its size
    pub(super) fn begin(&mut self, gl: &glow::Context, size: (i32, i32)) {
        let half = ((size.0 + 1) / 2, (size.1 + 1) / 2);

        // SAFETY: state changes and the storage of the texture owned by this pass on the live context
        unsafe {
            if self.size != half {
                gl.bind_texture(glow::TEXTURE_2D, Some(self.color));
                gl.tex_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    glow::RGBA8 as i32,
                    half.0,
                    half.1,
                    0,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    glow::PixelUnpackData::Slice(None),
                );
                for (key, value) in [
                    (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                    (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                    (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                    (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
                ] {
                    gl.tex_parameter_i32(glow::TEXTURE_2D, key, value as i32);
                }
                gl.bind_texture(glow::TEXTURE_2D, None);
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
                gl.framebuffer_texture_2d(
                    glow::FRAMEBUFFER,
                    glow::COLOR_ATTACHMENT0,
                    glow::TEXTURE_2D,
                    Some(self.color),
                    0,
                );
                self.size = half;
            }
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
            gl.viewport(0, 0, half.0, half.1);
            gl.clear_color(0.0, 0.0, 0.0, 0.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
        }
    }

    /// Back to the canvas (`size`, device pixels): the halo laid over the frame, the frame's blending set back
    pub(super) fn finish(&self, gl: &glow::Context, size: (i32, i32)) {
        // SAFETY: draws with objects owned by this pass on the live context; the state set back as `reset_state` has it
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.viewport(0, 0, size.0, size.1);
            gl.use_program(Some(self.program));
            gl.active_texture(glow::TEXTURE0 + unit::OWN[0]);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.color));
            gl.active_texture(glow::TEXTURE0);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            gl.bind_vertex_array(None);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
            gl.blend_func_separate(
                glow::SRC_ALPHA,
                glow::ONE_MINUS_SRC_ALPHA,
                glow::ONE,
                glow::ONE_MINUS_SRC_ALPHA,
            );
        }
    }

    /// Deletes the program, the framebuffer and its texture; the pass is not used afterwards
    pub(super) fn delete(&self, gl: &glow::Context) {
        // SAFETY: objects owned by this pass, not used afterwards
        unsafe {
            gl.delete_program(self.program);
            gl.delete_framebuffer(self.framebuffer);
            gl.delete_texture(self.color);
        }
    }
}
