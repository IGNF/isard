//! The mouse, the trackpad and the keys moving the camera, as the SDK's controls do in a browser (`ui/interaction.ts`,
//! its rates and easings): a drag pans, kept going on release (inertia); a right drag, or a drag with Ctrl or Shift,
//! turns and tilts around what the cursor grabbed; the wheel zooms around the cursor, eased, a trackpad's scroll and
//! pinch directly; the trackpad's rotation turns. Every gesture moves the engine's camera (`pan`, `zoomAt`, `rotate`,
//! the same code as the browser's) and asks for a frame: one is drawn at most per display refresh.

use isard_wgpu::Engine;
use winit::event::{ElementState, MouseButton, MouseScrollDelta};
use winit::keyboard::{KeyCode, ModifiersState};

/// Zoom levels per wheel pixel (a mouse notch is about 100 px: 1/3 of a level)
const WHEEL_RATE: f64 = 1.0 / 300.0;
/// CSS pixels a line of a wheel scrolls
const LINE_PIXELS: f64 = 100.0;
/// Time constant of the wheel zoom's easing (ms)
const WHEEL_EASE_MS: f64 = 47.0;
/// Degrees per pixel when rotating or tilting with the mouse
const ROTATE_RATE: f64 = 0.4;
/// Pan speed kept on release, decaying with this time constant (ms)
const INERTIA_DECAY: f64 = 280.0;
/// The drag's last moves the inertia's speed is measured on (ms)
const INERTIA_WINDOW: f64 = 50.0;
/// CSS pixels per arrow key press, degrees per Shift + arrow
const KEY_PAN: f64 = 100.0;
const KEY_TURN: f64 = 15.0;
const KEY_TILT: f64 = 10.0;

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
    /// The drag's recent moves: time (ms), dx, dy
    trail: Vec<(f64, f64, f64)>,
    /// The pan kept going: its speed (CSS pixels per ms), the point it is at
    inertia: Option<((f64, f64), (f64, f64))>,
    /// The wheel's zoom still to make, around a point
    wheel: Option<(f64, (f64, f64))>,
    /// The last step's time (ms)
    stepped: Option<f64>,
}

impl Controls {
    /// The modifier keys changed
    pub fn modifiers(&mut self, modifiers: ModifiersState) {
        self.modifiers = modifiers;
    }

    /// A button pressed or released at the cursor
    pub fn button(&mut self, engine: &mut Engine, button: MouseButton, state: ElementState, now: f64) {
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
                self.trail.clear();
                // Grabbing the map stops what was moving it
                (self.inertia, self.wheel) = (None, None);
            }
            ElementState::Released => match self.drag.take() {
                Some(Drag::Rotate) => engine.clear_pivot(),
                Some(Drag::Pan) => self.inertia = self.release_speed(now).map(|v| (v, (x, y))),
                None => {}
            },
        }
    }

    /// The pan's speed on release (the last moves'), if it is worth keeping
    fn release_speed(&self, now: f64) -> Option<(f64, f64)> {
        let recent: Vec<_> = self.trail.iter().filter(|(t, _, _)| now - t < INERTIA_WINDOW).collect();
        let first = recent.first()?;

        if recent.len() < 2 {
            return None;
        }

        let span = (now - first.0).max(16.0);
        let (dx, dy) = recent
            .iter()
            .fold((0.0, 0.0), |(sx, sy), (_, dx, dy)| (sx + dx, sy + dy));
        let speed = (dx / span, dy / span);

        (speed.0.hypot(speed.1) >= 0.1).then_some(speed)
    }

    /// The cursor moved (CSS pixels); whether the camera moved
    pub fn cursor(&mut self, engine: &mut Engine, (x, y): (f64, f64), now: f64) -> bool {
        let last = self.cursor.replace((x, y));
        let (Some(drag), Some((x0, y0))) = (self.drag, last) else {
            return false;
        };
        let (dx, dy) = (x - x0, y - y0);

        match drag {
            Drag::Rotate => engine.rotate(-dx * ROTATE_RATE, -dy * ROTATE_RATE),
            Drag::Pan => {
                engine.pan(x0, y0, x, y);
                self.trail.push((now, dx, dy));
            }
        }

        true
    }

    /// The wheel or a trackpad's scroll (`scale`: device pixels per CSS pixel)
    pub fn wheel(&mut self, engine: &mut Engine, delta: MouseScrollDelta, scale: f64) {
        let Some(at) = self.cursor else {
            return;
        };
        // As a browser's `deltaY`: positive scrolls down, zooms out
        let (pixels, direct) = match delta {
            MouseScrollDelta::LineDelta(_, y) => (-f64::from(y) * LINE_PIXELS, false),
            MouseScrollDelta::PixelDelta(p) => {
                let pixels = -p.y / scale;

                // A trackpad's small steps follow the fingers, without easing
                (pixels, pixels.abs() < 40.0)
            }
        };
        let delta = (-pixels * WHEEL_RATE).clamp(-1.0, 1.0);

        self.inertia = None;
        if direct {
            engine.zoom_at(delta, at.0, at.1);

            return;
        }

        let pending = self.wheel.map_or(0.0, |(p, _)| p);

        if self.wheel.is_none() {
            self.stepped = None;
        }
        self.wheel = Some((pending + delta, at));
    }

    /// A trackpad's pinch (its magnification since the last event)
    pub fn pinch(&mut self, engine: &mut Engine, delta: f64) {
        let Some((x, y)) = self.cursor.filter(|_| delta.is_finite() && delta > -1.0) else {
            return;
        };

        self.inertia = None;
        engine.zoom_at((1.0 + delta).log2(), x, y);
    }

    /// A trackpad's rotation (degrees, counterclockwise): the map turns with the fingers, stopping the pan going on
    pub fn rotation(&mut self, engine: &mut Engine, degrees: f32) {
        self.inertia = None;
        engine.rotate(f64::from(degrees), 0.0);
    }

    /// A key pressed: the arrows pan, with Shift they turn and tilt; whether the camera moved
    pub fn key(&mut self, engine: &mut Engine, key: KeyCode, size: (f64, f64)) -> bool {
        let (cx, cy) = (size.0 / 2.0, size.1 / 2.0);
        let shift = self.modifiers.shift_key();
        let (pan, turn) = match key {
            KeyCode::ArrowLeft => ((-KEY_PAN, 0.0), (-KEY_TURN, 0.0)),
            KeyCode::ArrowRight => ((KEY_PAN, 0.0), (KEY_TURN, 0.0)),
            KeyCode::ArrowUp => ((0.0, -KEY_PAN), (0.0, KEY_TILT)),
            KeyCode::ArrowDown => ((0.0, KEY_PAN), (0.0, -KEY_TILT)),
            _ => return false,
        };

        if shift {
            engine.rotate(turn.0, turn.1);
        } else {
            // The view moves the key's way: the ground the other
            engine.pan(cx, cy, cx - pan.0, cy - pan.1);
        }

        true
    }

    /// The moves that go on by themselves (the wheel's easing, the inertia), at `now` (ms); whether one goes on
    pub fn step(&mut self, engine: &mut Engine, now: f64) -> bool {
        // A frame's time, 64 ms at most (a stall jumps no further); the first step a frame's at 60 Hz
        let dt = self.stepped.map_or(1000.0 / 60.0, |t| (now - t).clamp(0.0, 64.0));

        self.stepped = Some(now);
        if let Some((pending, at)) = self.wheel {
            let share = 1.0 - (-dt / WHEEL_EASE_MS).exp();
            let last = pending.abs() < 0.002;
            let step = if last { pending } else { pending * share };

            engine.zoom_at(step, at.0, at.1);
            self.wheel = (!last).then_some((pending - step, at));
        }
        if let Some(((vx, vy), (x, y))) = self.inertia {
            let decay = (-dt / INERTIA_DECAY).exp();
            let next = (x + vx * dt, y + vy * dt);

            engine.pan(x, y, next.0, next.1);
            self.inertia = (vx.hypot(vy) * decay > 0.02).then_some(((vx * decay, vy * decay), next));
        }

        let going = self.wheel.is_some() || self.inertia.is_some();

        if !going {
            self.stepped = None;
        }

        going
    }
}
