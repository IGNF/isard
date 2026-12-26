//! The engine natively: a map drawn into a window, or headless into a texture of its own, its frames read back; its
//! host the application's (`isard_layers::xyz::native`)
use crate::Engine;
use isard_layers::xyz::native::Image;
use isard_system::native::block_on;
use std::rc::Rc;

/// A map drawn into a window, or headless into a texture of its own, its frames read back
impl Engine {
    /// A map drawn into `window` (`width` × `height` device pixels; `resize` gives its CSS size and pixel ratio) on the
    /// first adapter of Vulkan, Metal or DirectX 12 that draws into it; `antialias`: the 3D multisampled; `redraw`
    /// called when it needs a new frame
    ///
    /// # Errors
    ///
    /// No adapter for the window, or the device or its surface refused
    pub fn windowed<W>(
        window: std::sync::Arc<W>,
        (width, height): (u32, u32),
        antialias: bool,
        redraw: Rc<dyn Fn()>,
    ) -> Result<Self, String>
    where
        W: wgpu::WindowHandle + wgpu::rwh::HasDisplayHandle + std::fmt::Debug + 'static,
    {
        let mut descriptor = wgpu::InstanceDescriptor::new_with_display_handle(Box::new(window.clone()));

        descriptor.backends = wgpu::Backends::PRIMARY;

        let instance = wgpu::Instance::new(descriptor);
        let surface = instance.create_surface(window).map_err(|e| e.to_string())?;
        let gpu = block_on(isard_rhi::wgpu::device::Device::new(
            &instance,
            Some(surface),
            (width, height),
            (antialias, wgpu::Limits::downlevel_defaults()),
            isard_system::platform::error,
        ))?;

        Ok(Self::with_gpu(gpu, redraw))
    }

    /// Answers what the device has done since the last call (buffers mapped for reading: the GPU's timings, picking,
    /// the depth's copies), without waiting: a browser does it between its tasks, an application once a frame
    pub fn poll_device(&self) {
        let _ = self.wgpu.device.device.poll(wgpu::PollType::Poll);
    }

    /// How tiles load and show, any profile an application chooses (the page picks one of the two presets:
    /// `setImmediateLoading`)
    pub fn set_loading(&mut self, loading: isard_graphic_engine::streaming::budgets::LoadingProfile) {
        self.map_view.layered.map.loading = loading;
    }

    /// A map of `width` × `height` pixels on the first adapter of Vulkan, Metal or DirectX 12; `antialias`: the 3D
    /// multisampled; `redraw` called when it needs a new frame
    ///
    /// # Errors
    ///
    /// No adapter (no GPU nor software renderer), or the device refused
    pub fn headless(width: u32, height: u32, antialias: bool, redraw: Rc<dyn Fn()>) -> Result<Self, String> {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();

        descriptor.backends = wgpu::Backends::PRIMARY;

        let instance = wgpu::Instance::new(descriptor);
        let gpu = block_on(isard_rhi::wgpu::device::Device::new(
            &instance,
            None,
            (width, height),
            (antialias, wgpu::Limits::downlevel_defaults()),
            isard_system::platform::error,
        ))?;
        let mut engine = Self::with_gpu(gpu, redraw);

        engine.resize(f64::from(width), f64::from(height), 1.0);

        Ok(engine)
    }

    /// Waits until the GPU is done with the frames sent: a frame's whole time measured natively (`render`, then this)
    pub fn finish_gpu(&self) {
        let _ = self.wgpu.device.device.poll(wgpu::PollType::wait_indefinitely());
    }

    /// The last frame drawn: RGBA8, rows from the top; None but headless
    #[must_use]
    pub fn read_frame(&self) -> Option<Image> {
        let pixels = self.wgpu.device.read_target()?;

        Image::new(self.wgpu.device.config.width, self.wgpu.device.config.height, pixels)
    }
}
