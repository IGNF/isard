//! The mouse, the trackpad and the keys moving the camera, as the SDK's controls do in a browser (`ui/interaction.ts`,
//! its rates and easings): a drag pans, kept going on release (inertia); a right drag, or a drag with Ctrl or Shift,
//! turns and tilts around what the cursor grabbed; the wheel zooms around the cursor, eased, a trackpad's scroll and
//! pinch directly; the trackpad's rotation turns; the keys ease the camera. The events read here, what they do is the
//! engine's controls (`drag`, `release`, `wheel`, `key`: `isard_map::navigation::controls`, the same code as the
//! browser's), the inertia and the wheel's easing stepped in the engine's frame.

use isard_wgpu::Engine;
use winit::event::{ElementState, MouseButton, MouseScrollDelta};
use winit::keyboard::{KeyCode, ModifiersState};

/// CSS pixels a line of a wheel scrolls
const LINE_PIXELS: f64 = 100.0;
/// Degrees per pixel when rotating or tilting with the mouse
const ROTATE_RATE: f64 = 0.4;

/// What the pressed button does
#[derive(Clone, Copy, PartialEq)]
enum Drag {
    Pan,
    Rotate,
}

/// The controls' state between events
#[derive(Default)]
pub struct Controls {
    /// The cursor (CSS pixels)
    cursor: Option<(f64, f64)>,
    modifiers: ModifiersState,
    drag: Option<Drag>,
}

impl Controls {
    /// The modifier keys changed
    pub fn modifiers(&mut self, modifiers: ModifiersState) {
        self.modifiers = modifiers;
    }

    /// A button pressed or released at the cursor
    pub fn button(&mut self, engine: &mut Engine, button: MouseButton, state: ElementState) {
        let Some((x, y)) = self.cursor else {
            return;
        };

        match state {
            ElementState::Pressed => {
                let rotate = button == MouseButton::Right
                    || (button == MouseButton::Left && (self.modifiers.control_key() || self.modifiers.shift_key()));

                if !rotate && button != MouseButton::Left {
                    return;
                }
                // A turn goes around what the cursor grabbed (a roof, the relief)
                if rotate {
                    engine.set_pivot(x, y);
                } else {
                    engine.clear_pivot();
                }
                self.drag = Some(if rotate { Drag::Rotate } else { Drag::Pan });
                // Grabbing the map stops what was moving it
                engine.grab();
            }
            ElementState::Released => match self.drag.take() {
                Some(Drag::Rotate) => engine.clear_pivot(),
                Some(Drag::Pan) => {
                    engine.release(x, y);
                }
                None => {}
            },
        }
    }

    /// The cursor moved (CSS pixels); whether the camera moved
    pub fn cursor(&mut self, engine: &mut Engine, (x, y): (f64, f64)) -> bool {
        let last = self.cursor.replace((x, y));
        let (Some(drag), Some((x0, y0))) = (self.drag, last) else {
            return false;
        };
        let (dx, dy) = (x - x0, y - y0);

        match drag {
            Drag::Rotate => engine.rotate(-dx * ROTATE_RATE, -dy * ROTATE_RATE),
            Drag::Pan => engine.drag(x0, y0, x, y),
        }

        true
    }

    /// The wheel or a trackpad's scroll (`scale`: device pixels per CSS pixel)
    pub fn wheel(&mut self, engine: &mut Engine, delta: MouseScrollDelta, scale: f64) {
        let Some(at) = self.cursor else {
            return;
        };
        // As a browser's `deltaY`: positive scrolls down, zooms out
        let (pixels, in_pixels) = match delta {
            MouseScrollDelta::LineDelta(_, y) => (-f64::from(y) * LINE_PIXELS, false),
            MouseScrollDelta::PixelDelta(p) => (-p.y / scale, true),
        };

        engine.wheel(pixels, in_pixels, at.0, at.1, 1.0);
    }

    /// A trackpad's pinch (its magnification since the last event)
    pub fn pinch(&mut self, engine: &mut Engine, delta: f64) {
        let Some((x, y)) = self.cursor.filter(|_| delta.is_finite() && delta > -1.0) else {
            return;
        };

        engine.grab();
        engine.zoom_at((1.0 + delta).log2(), x, y);
    }

    /// A trackpad's rotation (degrees, counterclockwise): the map turns with the fingers, stopping the pan going on
    pub fn rotation(engine: &mut Engine, degrees: f32) {
        engine.grab();
        engine.rotate(f64::from(degrees), 0.0);
    }

    /// A key pressed: the arrows pan, with Shift they turn and tilt, + and - zoom, 0 faces north, eased as on the
    /// page (`isard_map::navigation::controls`); whether the camera moves
    pub fn key(&mut self, engine: &mut Engine, key: KeyCode) -> bool {
        // As the DOM's `KeyboardEvent.key` names them
        let name = match key {
            KeyCode::ArrowLeft => "ArrowLeft",
            KeyCode::ArrowRight => "ArrowRight",
            KeyCode::ArrowUp => "ArrowUp",
            KeyCode::ArrowDown => "ArrowDown",
            KeyCode::Equal | KeyCode::NumpadAdd => "+",
            KeyCode::Minus | KeyCode::NumpadSubtract => "-",
            KeyCode::Digit0 | KeyCode::Numpad0 => "0",
            _ => return false,
        };

        engine.key(name, self.modifiers.shift_key(), false)
    }
}
