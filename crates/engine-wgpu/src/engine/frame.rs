//! The frame loop: the backdrop, then (ported next) the ground and the layers over it, bottom to top.

use super::Engine;
use crate::render::backdrop::globe;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
impl Engine {
    /// Draws a frame; true while something is still loading (a new frame will be asked through `redraw`)
    pub fn render(&mut self) -> bool {
        self.frame += 1;
        self.follow_relief();

        let view = self.camera.view();
        let (w, h) = (
            (self.camera.width * self.pixel_ratio).round() as u32,
            (self.camera.height * self.pixel_ratio).round() as u32,
        );

        self.gpu.resize(w, h);

        let (wgpu::CurrentSurfaceTexture::Success(frame) | wgpu::CurrentSurfaceTexture::Suboptimal(frame)) =
            self.gpu.surface.get_current_texture()
        else {
            return false;
        };
        // The sky and the globe base, under everything; both lie as deep as the lowest ground under relief (a canyon
        // at the horizon shows the halo beyond, not the base)
        let depth = globe::depth(&view, None);

        self.sky.prepare(&self.gpu.queue, &view, depth);
        self.globe.prepare(&self.gpu.queue, &view, depth);

        let target = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let [r, g, b] = self.background.map(f64::from);

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("frame"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });

            self.sky.draw(&mut pass);
            self.globe.draw(&mut pass, &self.grid);
        }
        self.gpu.queue.submit([encoder.finish()]);
        self.gpu.queue.present(frame);

        false
    }
}
