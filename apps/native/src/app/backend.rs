//! What the application asks of a graphics backend besides drawing (`isard_rhi::encode::Backend`): to be made for a
//! window or without one, the size of its frames, its last frame read back, the time its frames take. The two backends
//! the application draws through: wgpu (Metal, Vulkan or DirectX 12), and Metal without it on Apple's systems.

#[cfg(target_vendor = "apple")]
use super::window::{fit_layer, metal_layer, window_size};
#[cfg(target_vendor = "apple")]
use isard_graphic_engine::renderer::graph::timed::WHOLE_FRAME;
use isard_rhi::encode::Backend;
#[cfg(target_vendor = "apple")]
use isard_rhi::metal::frame::{Metal, Output as MetalOutput};
use isard_rhi::wgpu::device::Device;
use isard_rhi::wgpu::frame::{Output as WgpuOutput, Wgpu};
use isard_system::native::block_on;
use isard_system::platform;
#[cfg(target_vendor = "apple")]
use objc2::{rc::Retained, runtime::ProtocolObject};
#[cfg(target_vendor = "apple")]
use objc2_quartz_core::{CAMetalDrawable, CAMetalLayer};
use std::sync::Arc;
use winit::window::Window;

/// A backend of `isard-rhi` as the application uses it: in its window, or without one (`--screenshot`, the tests)
pub trait NativeBackend: Backend + Sized + 'static {
    /// What a window's frames go through, kept beside the backend
    type Surface;

    /// The backend without a window, its frames of `size` pixels read back, `antialias`ed (multisampled) or not
    ///
    /// # Errors
    ///
    /// No GPU this backend draws with
    fn headless(size: (u32, u32), antialias: bool) -> Result<Self, String>;

    /// The backend drawing into `window`, `size` device pixels, `antialias`ed or not, and what its frames go through
    ///
    /// # Errors
    ///
    /// No GPU this backend draws with, or the window refused
    fn windowed(window: &Arc<Window>, size: (u32, u32), antialias: bool) -> Result<(Self, Self::Surface), String>;

    /// The size of the window's frames (device pixels), at `ratio` device pixels per CSS pixel
    fn window_size(window: &Window, surface: &Self::Surface, ratio: f64) -> (u32, u32);

    /// What draws, as the application prints it
    fn name(&self) -> String;

    /// Whether it draws into targets of half floats (a network's halo)
    fn float_targets(&self) -> bool;

    /// The next frames at `size` device pixels
    fn resize(&mut self, size: (u32, u32));

    /// Runs `draw` with where the next frame goes: the window's `surface` at `ratio` device pixels per CSS pixel, or
    /// the backend's own target without a window. Whether it ran: a window may have nothing to draw into for a while
    /// (its images all in use, the window hidden), the frame then skipped
    ///
    /// # Errors
    ///
    /// `draw`'s
    fn draw_into(
        &self,
        surface: Option<&Self::Surface>,
        ratio: f64,
        draw: impl for<'o> FnOnce(&'o Self, Self::Output<'o>) -> Result<bool, String>,
    ) -> Result<bool, String>;

    /// Takes in what the GPU has finished, without waiting: once a frame
    ///
    /// # Errors
    ///
    /// When wgpu cannot wait for the GPU's work (a lost device is fatal, not an error here)
    fn poll(&self) -> Result<(), String>;

    /// Waits until the GPU is done with the frames sent
    ///
    /// # Errors
    ///
    /// When wgpu cannot wait for the GPU's work (a lost device is fatal, not an error here)
    fn finish(&self) -> Result<(), String>;

    /// The last frame drawn without a window: RGBA8, rows from the top; waits for the GPU
    ///
    /// # Errors
    ///
    /// When no frame was drawn there
    fn read_target(&self) -> Result<Vec<u8>, String>;

    /// Measures the frames' time on the GPU from now on, or no more; whether the GPU can
    fn set_measured(&mut self, on: bool) -> bool;

    /// The last frame measured: its number, then three numbers a part (its kind, its layer's id or -1, its
    /// milliseconds), as the page's `gpuTimings` gives them; empty when none was
    fn measured(&self) -> Vec<f64>;
}

impl NativeBackend for Wgpu {
    /// The window's surface is the device's own target
    type Surface = ();

    fn headless(size: (u32, u32), antialias: bool) -> Result<Self, String> {
        Self::new(block_on(Device::headless(size, antialias, platform::error))?)
    }

    fn windowed(window: &Arc<Window>, size: (u32, u32), antialias: bool) -> Result<(Self, ()), String> {
        let device = block_on(Device::windowed(window.clone(), size, antialias, platform::error))?;

        Ok((Self::new(device)?, ()))
    }

    fn window_size(window: &Window, (): &(), _ratio: f64) -> (u32, u32) {
        window.inner_size().into()
    }

    fn name(&self) -> String {
        self.device.backend.clone()
    }

    fn float_targets(&self) -> bool {
        self.device.float_targets
    }

    fn resize(&mut self, (width, height): (u32, u32)) {
        self.device.resize(width, height);
    }

    fn draw_into(
        &self,
        _surface: Option<&()>,
        _ratio: f64,
        draw: impl for<'o> FnOnce(&'o Self, WgpuOutput<'o>) -> Result<bool, String>,
    ) -> Result<bool, String> {
        draw(self, WgpuOutput::Target)
    }

    fn poll(&self) -> Result<(), String> {
        self.device.poll()
    }

    fn finish(&self) -> Result<(), String> {
        self.device.finish()
    }

    fn read_target(&self) -> Result<Vec<u8>, String> {
        self.device
            .read_target()
            .ok_or_else(|| "no frame drawn to read back".to_owned())
    }

    fn set_measured(&mut self, on: bool) -> bool {
        self.set_timed(on)
    }

    fn measured(&self) -> Vec<f64> {
        let Some((frame, parts)) = self.times() else {
            return Vec::new();
        };
        let parts = parts
            .iter()
            .flat_map(|&(part, ms)| [f64::from(part.kind), part.item.map_or(-1.0, f64::from), ms]);

        std::iter::once(frame as f64).chain(parts).collect()
    }
}

#[cfg(target_vendor = "apple")]
impl NativeBackend for Metal {
    /// The layer over the window's view, whose drawables the frames are drawn into
    type Surface = Retained<CAMetalLayer>;

    fn headless(size: (u32, u32), antialias: bool) -> Result<Self, String> {
        Self::headless(size)
            .map(|metal| metal.antialiased(antialias))
            .ok_or_else(|| "no Metal device".to_owned())
    }

    fn windowed(window: &Arc<Window>, size: (u32, u32), antialias: bool) -> Result<(Self, Self::Surface), String> {
        let metal = Self::windowed(size).ok_or("no Metal device")?.antialiased(antialias);
        let layer = metal_layer(window, &metal)?;

        Ok((metal, layer))
    }

    fn window_size(window: &Window, layer: &Self::Surface, ratio: f64) -> (u32, u32) {
        window_size(window, layer, ratio)
    }

    fn name(&self) -> String {
        "Metal (isard-rhi)".to_owned()
    }

    fn float_targets(&self) -> bool {
        true
    }

    fn resize(&mut self, size: (u32, u32)) {
        self.resize_frame(size);
    }

    fn draw_into(
        &self,
        layer: Option<&Self::Surface>,
        ratio: f64,
        draw: impl for<'o> FnOnce(&'o Self, MetalOutput<'o>) -> Result<bool, String>,
    ) -> Result<bool, String> {
        let Some(layer) = layer else {
            return draw(self, MetalOutput::Target);
        };
        let size = self.size();

        fit_layer(layer, size, ratio);
        layer.setDrawableSize(objc2_core_foundation::CGSize::new(f64::from(size.0), f64::from(size.1)));

        // None after a second without a free drawable (`CAMetalLayer.allowsNextDrawableTimeout`): not an error
        let Some(drawable) = layer.nextDrawable() else {
            return Ok(false);
        };

        draw(
            self,
            MetalOutput::Drawable(&drawable.texture(), ProtocolObject::from_ref(&*drawable)),
        )
    }

    /// Metal's command buffers are looked at as they are read: nothing to take in
    fn poll(&self) -> Result<(), String> {
        Ok(())
    }

    fn finish(&self) -> Result<(), String> {
        Self::finish(self)
    }

    fn read_target(&self) -> Result<Vec<u8>, String> {
        Self::read_target(self)
    }

    fn set_measured(&mut self, on: bool) -> bool {
        self.set_timed(on);

        true
    }

    fn measured(&self) -> Vec<f64> {
        self.time()
            .map(|(frame, ms)| vec![frame as f64, f64::from(WHOLE_FRAME), -1.0, ms])
            .unwrap_or_default()
    }
}
