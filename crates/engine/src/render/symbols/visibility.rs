//! The labels' visibility read back for the placement: a point per label drawn into a small target where nothing solid
//! stands before its anchor (`VISIBILITY_VERTEX`), read without waiting for the GPU (into a pixel pack buffer behind a
//! fence, taken on a later frame once the GPU is past it). A label hidden by a building then takes no room from the
//! labels that show: the next placement leaves it out.

use super::shaders::{VISIBILITY_FRAGMENT, VISIBILITY_VERTEX};
use crate::layer::Frame;
use crate::render::drape::Drape;
use crate::render::gl::{self, Objects, unit};
use crate::render::overlay::Overlay;
use glam::DVec2;
use glow::HasContext;

/// Labels across a row of the target
const COLUMNS: i32 = 256;

/// Frames a read waits for its fence before it is taken all the same (a GPU that never signals it would keep the map
/// drawing)
const PATIENCE: u32 = 8;

/// A read in flight: its fence (none if the GPU could not make one: taken on the next frame), how many labels it covers
/// and the frames it has waited
#[derive(Clone, Copy)]
struct Read {
    fence: Option<glow::Fence>,
    count: usize,
    waited: u32,
}

/// The visibility pass and its read in flight
pub(super) struct Visibility {
    overlay: Overlay,
    target_u: Option<glow::UniformLocation>,
    depths_u: Option<glow::UniformLocation>,
    vao: glow::VertexArray,
    framebuffer: glow::Framebuffer,
    pack: glow::Buffer,
    /// The target and its rows, made at the first read and again when more labels need more rows (the pack buffer
    /// with it)
    target: Option<(glow::Texture, i32)>,
    pending: Option<Read>,
}

impl Visibility {
    /// The pass, its target made at its first read; `labels_unit`: the unit of the labels' table
    pub(super) fn new(gl: &glow::Context, labels_unit: u32) -> Result<Self, String> {
        // Everything created is deleted again if a step fails
        let mut objects = Objects::new(gl);
        let overlay = Overlay::new(&mut objects, gl, &[VISIBILITY_VERTEX], &[VISIBILITY_FRAGMENT])?;
        let vao = objects.vertex_array()?;
        let framebuffer = objects.framebuffer()?;
        let pack = objects.buffer()?;

        objects.keep();

        let [labels, scene, target_u, depths_u] = gl::uniforms(
            gl,
            overlay.program,
            ["u_labels", "u_scene_depth", "u_target", "u_depths"],
        );

        gl::sampler_units(
            gl,
            overlay.program,
            &[(labels.as_ref(), labels_unit), (scene.as_ref(), unit::SCENE_DEPTH)],
        );

        Ok(Self {
            overlay,
            target_u,
            depths_u,
            vao,
            framebuffer,
            pack,
            target: None,
            pending: None,
        })
    }

    /// Draws the visibility of `count` labels and starts reading it back, unless a read is in flight (false: asked
    /// again once it is done); the labels' table and the scene's depth bound to their units, `origin` and `drape` the
    /// layer's
    pub(super) fn request(
        &mut self,
        frame: &Frame,
        origin: DVec2,
        (depth_bias, drape): (f64, &Drape),
        count: usize,
    ) -> bool {
        if self.pending.is_some() {
            return false;
        }
        if count == 0 {
            return true;
        }

        let (gl, view) = (frame.gl, frame.view);
        let rows = (count as i32 + COLUMNS - 1) / COLUMNS;

        // SAFETY: offscreen pass on objects owned by the pass, the default framebuffer, viewport and state set back
        unsafe {
            if self.target.is_none_or(|(_, made)| made < rows) {
                if let Some((texture, _)) = self.target.take() {
                    gl.delete_texture(texture);
                }

                let Ok(texture) = gl.create_texture() else {
                    return true;
                };

                gl.bind_texture(glow::TEXTURE_2D, Some(texture));
                gl.tex_storage_2d(glow::TEXTURE_2D, 1, glow::RGBA8, COLUMNS, rows);
                gl.bind_texture(glow::TEXTURE_2D, None);
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
                gl.framebuffer_texture_2d(
                    glow::FRAMEBUFFER,
                    glow::COLOR_ATTACHMENT0,
                    glow::TEXTURE_2D,
                    Some(texture),
                    0,
                );
                gl.bind_buffer(glow::PIXEL_PACK_BUFFER, Some(self.pack));
                gl.buffer_data_size(glow::PIXEL_PACK_BUFFER, COLUMNS * rows * 4, glow::STREAM_READ);
                gl.bind_buffer(glow::PIXEL_PACK_BUFFER, None);
                self.target = Some((texture, rows));
            }
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(self.framebuffer));
            gl.viewport(0, 0, COLUMNS, rows);
            gl.disable(glow::BLEND);
            self.overlay.begin(frame, origin, depth_bias, drape);
            gl.uniform_2_f32(self.target_u.as_ref(), COLUMNS as f32, rows as f32);
            gl.uniform_3_f32(
                self.depths_u.as_ref(),
                view.near as f32,
                view.far as f32,
                view.vertical as f32,
            );
            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::POINTS, 0, count as i32);
            gl.bind_vertex_array(None);
            gl.bind_buffer(glow::PIXEL_PACK_BUFFER, Some(self.pack));
            gl.read_pixels(
                0,
                0,
                COLUMNS,
                rows,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelPackData::BufferOffset(0),
            );
            gl.bind_buffer(glow::PIXEL_PACK_BUFFER, None);
            self.pending = Some(Read {
                fence: gl.fence_sync(glow::SYNC_GPU_COMMANDS_COMPLETE, 0).ok(),
                count,
                waited: 0,
            });
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.viewport(
                0,
                0,
                (frame.camera.width * frame.pixel_ratio).round() as i32,
                (frame.camera.height * frame.pixel_ratio).round() as i32,
            );
        }
        gl::reset_state(gl);

        true
    }

    /// Whether a read is in flight
    pub(super) fn waiting(&self) -> bool {
        self.pending.is_some()
    }

    /// The labels hidden, once the GPU is past the read in flight (none before)
    pub(super) fn poll(&mut self, gl: &glow::Context) -> Option<Vec<bool>> {
        let read = self.pending?;

        // SAFETY: a fence and a buffer owned by the pass, read once the GPU is done with them (or past its patience)
        unsafe {
            if let Some(fence) = read.fence {
                if read.waited < PATIENCE
                    && gl.get_sync_parameter_i32(fence, glow::SYNC_STATUS) != glow::SIGNALED as i32
                {
                    self.pending = Some(Read {
                        waited: read.waited + 1,
                        ..read
                    });

                    return None;
                }
                gl.delete_sync(fence);
            }
            self.pending = None;

            let mut texels = vec![0u8; read.count * 4];

            gl.bind_buffer(glow::PIXEL_PACK_BUFFER, Some(self.pack));
            gl.get_buffer_sub_data(glow::PIXEL_PACK_BUFFER, 0, &mut texels);
            gl.bind_buffer(glow::PIXEL_PACK_BUFFER, None);

            Some(texels.as_chunks::<4>().0.iter().map(|t| t[0] < 128).collect())
        }
    }

    pub(super) fn delete(&mut self, gl: &glow::Context) {
        // SAFETY: objects owned by the pass, not used afterwards
        unsafe {
            if let Some(fence) = self.pending.take().and_then(|r| r.fence) {
                gl.delete_sync(fence);
            }
            if let Some((texture, _)) = self.target.take() {
                gl.delete_texture(texture);
            }
            gl.delete_buffer(self.pack);
            gl.delete_framebuffer(self.framebuffer);
            gl.delete_program(self.overlay.program);
            gl.delete_vertex_array(self.vao);
        }
    }
}
