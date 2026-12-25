//! The application's window as Metal draws into it: its `CAMetalLayer` over the window's view, on macOS and on iOS, the
//! size of its frames, the layer kept at that size.

use isard_rhi::metal::frame::{Metal, WINDOW_COLOR};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_quartz_core::CAMetalLayer;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

/// The window's view given a `CAMetalLayer` on the renderer's device, BGRA8 (`WINDOW_COLOR`)
pub fn metal_layer(window: &Window, metal: &Metal) -> Result<Retained<CAMetalLayer>, String> {
    let handle = window.window_handle().map_err(|e| e.to_string())?;
    let layer = CAMetalLayer::new();

    layer.setDevice(Some(metal.device().metal()));
    layer.setPixelFormat(WINDOW_COLOR);
    layer.setFramebufferOnly(true);
    layer.setContentsScale(window.scale_factor());

    match handle.as_raw() {
        // SAFETY: the window's view (an NSView, alive as long as the window), given the layer it draws through
        RawWindowHandle::AppKit(appkit) => unsafe {
            let view: &AnyObject = appkit.ns_view.cast().as_ref();
            let _: () = objc2::msg_send![view, setWantsLayer: true];
            let _: () = objc2::msg_send![view, setLayer: &*layer];
        },
        // SAFETY: the window's view (a UIView, alive as long as the window): its own layer stays, the Metal layer
        // over it, made the view's size at each frame (`fit_layer`)
        RawWindowHandle::UiKit(uikit) => unsafe {
            let view: &AnyObject = uikit.ui_view.cast().as_ref();
            let own: *mut AnyObject = objc2::msg_send![view, layer];
            let _: () = objc2::msg_send![own, addSublayer: &*layer];

            #[cfg(target_os = "ios")]
            super::scene::window_opened(view);
        },
        _ => return Err("neither an AppKit nor a UIKit window".into()),
    }

    Ok(layer)
}

/// The frame's size (device pixels): on iOS the view's whole layer, under the safe areas too (winit's sizes leave them
/// out), else the window's inner size
pub fn window_size(window: &Window, layer: &CAMetalLayer, ratio: f64) -> (u32, u32) {
    let size = window.inner_size();

    if !cfg!(target_os = "ios") {
        return (size.width, size.height);
    }

    // The topmost layer over the Metal layer: the window's, the whole screen (winit's view stops at the safe areas)
    let top = std::iter::successors(layer.superlayer(), |above| above.superlayer()).last();
    let bounds = top.map(|top| top.bounds());

    bounds.map_or((size.width, size.height), |b| {
        (
            (b.size.width * ratio).round() as u32,
            (b.size.height * ratio).round() as u32,
        )
    })
}

/// The Metal layer made the window's size (`size` device pixels at `ratio`): over a `UIKit` view, a sublayer laid by
/// hand; an `AppKit` view's own layer follows the view
pub fn fit_layer(layer: &CAMetalLayer, size: (u32, u32), ratio: f64) {
    use objc2_core_foundation::{CGPoint, CGRect, CGSize};

    if cfg!(target_os = "ios") {
        layer.setFrame(CGRect::new(
            CGPoint::new(0.0, 0.0),
            CGSize::new(f64::from(size.0) / ratio, f64::from(size.1) / ratio),
        ));
    }
}
