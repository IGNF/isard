//! The mouse, the trackpad and the keys moving the camera, as the SDK's controls do in a browser (`ui/interaction.ts`,
//! its rates and easings): a drag pans, kept going on release (inertia); a right drag, or a drag with Ctrl or Shift,
//! turns and tilts around what the cursor grabbed; the wheel zooms around the cursor, eased, a trackpad's scroll and
//! pinch directly; the trackpad's rotation turns; the keys ease the camera. The events read here, what they do is the
//! engine's controls (`drag`, `release`, `wheel`, `key`: `isard_map::navigation::controls`, the same code as the
//! browser's), the inertia and the wheel's easing stepped in the engine's frame. At street level, W A S D E Q fly the
//! eye while held, faster with Shift. The rates are the controls' (`isard_map::navigation::controls`): this file hands
//! over winit's raw values. The same for the map on wgpu and on Metal (`Gestures`).

use isard_map::navigation::controls::Scroll;
use winit::event::{ElementState, MouseButton, MouseScrollDelta};
use winit::keyboard::{KeyCode, ModifiersState};

/// What the camera's controls ask of a map: the engine's on wgpu (`isard_bindings_engine::Engine`), the map's navigation on Metal;
/// each the same call of `isard_map::navigation::Navigation` with the map's surfaces and its clock
pub trait Gestures {
    /// The map grabbed (a press): what moved by itself stops
    fn grab(&mut self);
    /// The drag panned from a screen point to another (CSS pixels)
    fn drag(&mut self, x0: f64, y0: f64, x1: f64, y1: f64);
    /// The drag released at a screen point: the pan kept going (inertia); whether it goes on
    fn release(&mut self, x: f64, y: f64) -> bool;
    /// A wheel's scroll around a screen point, at `speed`
    fn wheel(&mut self, scroll: Scroll, x: f64, y: f64, speed: f64);
    /// A drag with the right button (or Ctrl, Shift) of `dx`, `dy` CSS pixels at `speed`: the camera turns and tilts
    fn turn(&mut self, dx: f64, dy: f64, speed: f64);
    /// Zooms by `delta` levels around a screen point at once
    fn zoom_at(&mut self, delta: f64, x: f64, y: f64);
    /// Turns and tilts (degrees), around the pivot if one is set
    fn rotate(&mut self, bearing: f64, pitch: f64);
    /// The turns go around what is drawn under a screen point; whether something is
    fn set_pivot(&mut self, x: f64, y: f64) -> bool;
    /// The turns go around the screen center again
    fn clear_pivot(&mut self);
    /// A key pressed (`KeyboardEvent.key`); whether it is one of the map's
    fn key(&mut self, name: &str, shift: bool, reduced: bool) -> bool;
    /// A key pressed or released (`KeyboardEvent.code`) at the flight's speed, faster with Shift; whether it is one of
    /// the flight's and the camera at street level
    fn fly_key(&mut self, code: &str, down: bool, shift: bool, speed: f64) -> bool;
    /// The flight's keys all released (the window lost the focus)
    fn stop_flying(&mut self);
}

impl Gestures for isard_bindings_engine::Engine {
    fn grab(&mut self) {
        Self::grab(self);
    }

    fn drag(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        Self::drag(self, x0, y0, x1, y1);
    }

    fn release(&mut self, x: f64, y: f64) -> bool {
        Self::release(self, x, y)
    }

    fn wheel(&mut self, scroll: Scroll, x: f64, y: f64, speed: f64) {
        Self::scroll(self, scroll, x, y, speed);
    }

    fn turn(&mut self, dx: f64, dy: f64, speed: f64) {
        Self::turn(self, dx, dy, speed);
    }

    fn zoom_at(&mut self, delta: f64, x: f64, y: f64) {
        Self::zoom_at(self, delta, x, y);
    }

    fn rotate(&mut self, bearing: f64, pitch: f64) {
        Self::rotate(self, bearing, pitch);
    }

    fn set_pivot(&mut self, x: f64, y: f64) -> bool {
        Self::set_pivot(self, x, y)
    }

    fn clear_pivot(&mut self) {
        Self::clear_pivot(self);
    }

    fn key(&mut self, name: &str, shift: bool, reduced: bool) -> bool {
        Self::key(self, name, shift, reduced)
    }

    fn fly_key(&mut self, code: &str, down: bool, shift: bool, speed: f64) -> bool {
        Self::fly_key(self, code, down, shift, speed)
    }

    fn stop_flying(&mut self) {
        Self::stop_flying(self);
    }
}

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
    pub fn button(&mut self, engine: &mut impl Gestures, button: MouseButton, state: ElementState) {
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
    pub fn cursor(&mut self, engine: &mut impl Gestures, (x, y): (f64, f64)) -> bool {
        let last = self.cursor.replace((x, y));
        let (Some(drag), Some((x0, y0))) = (self.drag, last) else {
            return false;
        };
        let (dx, dy) = (x - x0, y - y0);

        match drag {
            Drag::Rotate => engine.turn(dx, dy, 1.0),
            Drag::Pan => engine.drag(x0, y0, x, y),
        }

        true
    }

    /// The wheel or a trackpad's scroll (`scale`: device pixels per CSS pixel)
    pub fn wheel(&mut self, engine: &mut impl Gestures, delta: MouseScrollDelta, scale: f64) {
        let Some(at) = self.cursor else {
            return;
        };
        // Positive down (zooming out) as a browser's `deltaY`, winit's up
        let scroll = match delta {
            MouseScrollDelta::LineDelta(_, y) => Scroll::Notches(-f64::from(y)),
            MouseScrollDelta::PixelDelta(p) => Scroll::Pixels(-p.y / scale),
        };

        engine.wheel(scroll, at.0, at.1, 1.0);
    }

    /// A trackpad's pinch (its magnification since the last event)
    pub fn pinch(&mut self, engine: &mut impl Gestures, delta: f64) {
        let Some((x, y)) = self.cursor.filter(|_| delta.is_finite() && delta > -1.0) else {
            return;
        };

        engine.grab();
        engine.zoom_at((1.0 + delta).log2(), x, y);
    }

    /// A trackpad's rotation (degrees, counterclockwise): the map turns with the fingers, stopping the pan going on
    pub fn rotation(engine: &mut impl Gestures, degrees: f32) {
        engine.grab();
        engine.rotate(f64::from(degrees), 0.0);
    }

    /// A key pressed or released: at street level W A S D E Q fly the eye while held (every key tells the flight's
    /// speed, Shift's own included, as on the page); else, pressed, the arrows pan, with Shift they turn and tilt, +
    /// and - zoom, 0 faces north, eased as on the page (`isard_map::navigation::controls`); whether the camera moves
    pub fn key(&mut self, engine: &mut impl Gestures, key: KeyCode, state: ElementState) -> bool {
        let down = state == ElementState::Pressed;
        // Shift's own event comes before the modifiers' change
        let shift = match key {
            KeyCode::ShiftLeft | KeyCode::ShiftRight => down,
            _ => self.modifiers.shift_key(),
        };
        // As the DOM's `KeyboardEvent.code` names them
        let code = match key {
            KeyCode::KeyW => "KeyW",
            KeyCode::KeyA => "KeyA",
            KeyCode::KeyS => "KeyS",
            KeyCode::KeyD => "KeyD",
            KeyCode::KeyE => "KeyE",
            KeyCode::KeyQ => "KeyQ",
            KeyCode::ShiftLeft => "ShiftLeft",
            KeyCode::ShiftRight => "ShiftRight",
            _ => "",
        };

        if engine.fly_key(code, down, shift, 1.0) {
            return true;
        }
        if !down {
            return false;
        }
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

        engine.key(name, shift, false)
    }

    /// The window lost the focus: the flight's keys count as released
    pub fn unfocused(engine: &mut impl Gestures) {
        engine.stop_flying();
    }
}
