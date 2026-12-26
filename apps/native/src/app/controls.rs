//! The mouse, the trackpad and the keys moving the camera, as the SDK's controls do in a browser (`ui/interaction.ts`,
//! its rates and easings): a drag pans, kept going on release (inertia); a right drag, or a drag with Ctrl or Shift,
//! turns and tilts around what the cursor grabbed; the wheel zooms around the cursor, eased, a trackpad's scroll and
//! pinch directly; the trackpad's rotation turns; the keys ease the camera. The events read here, what they do is the
//! map's controls (`drag`, `release`, `wheel`, `key`: `isard_map::navigation::controls`, the same code as the
//! browser's), the inertia and the wheel's easing stepped in the engine's frame. At street level, W A S D E Q fly the
//! eye while held, faster with Shift. The rates are the controls' (`isard_map::navigation::controls`): this file hands
//! over winit's raw values.

use super::backend::NativeBackend;
use super::native_map::NativeMap;
use isard_map::navigation::controls::Scroll;
use winit::event::{ElementState, MouseButton, MouseScrollDelta};
use winit::keyboard::{KeyCode, ModifiersState};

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
    pub fn button(&mut self, map: &mut NativeMap<impl NativeBackend>, button: MouseButton, state: ElementState) {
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
                    map.set_pivot(x, y);
                } else {
                    map.clear_pivot();
                }
                self.drag = Some(if rotate { Drag::Rotate } else { Drag::Pan });
                // Grabbing the map stops what was moving it
                map.grab();
            }
            ElementState::Released => match self.drag.take() {
                Some(Drag::Rotate) => map.clear_pivot(),
                Some(Drag::Pan) => {
                    map.release(x, y);
                }
                None => {}
            },
        }
    }

    /// The cursor moved (CSS pixels); whether the camera moved
    pub fn cursor(&mut self, map: &mut NativeMap<impl NativeBackend>, (x, y): (f64, f64)) -> bool {
        let last = self.cursor.replace((x, y));
        let (Some(drag), Some((x0, y0))) = (self.drag, last) else {
            return false;
        };
        let (dx, dy) = (x - x0, y - y0);

        match drag {
            Drag::Rotate => map.turn(dx, dy, 1.0),
            Drag::Pan => map.drag(x0, y0, x, y),
        }

        true
    }

    /// The wheel or a trackpad's scroll (`scale`: device pixels per CSS pixel)
    pub fn wheel(&mut self, map: &mut NativeMap<impl NativeBackend>, delta: MouseScrollDelta, scale: f64) {
        let Some(at) = self.cursor else {
            return;
        };
        // Positive down (zooming out) as a browser's `deltaY`, winit's up
        let scroll = match delta {
            MouseScrollDelta::LineDelta(_, y) => Scroll::Notches(-f64::from(y)),
            MouseScrollDelta::PixelDelta(p) => Scroll::Pixels(-p.y / scale),
        };

        map.wheel(scroll, at.0, at.1, 1.0);
    }

    /// A trackpad's pinch (its magnification since the last event)
    pub fn pinch(&mut self, map: &mut NativeMap<impl NativeBackend>, delta: f64) {
        let Some((x, y)) = self.cursor.filter(|_| delta.is_finite() && delta > -1.0) else {
            return;
        };

        map.grab();
        map.zoom_at((1.0 + delta).log2(), x, y);
    }

    /// A trackpad's rotation (degrees, counterclockwise): the map turns with the fingers, stopping the pan going on
    pub fn rotation(map: &mut NativeMap<impl NativeBackend>, degrees: f32) {
        map.grab();
        map.rotate(f64::from(degrees), 0.0);
    }

    /// A key pressed or released: at street level W A S D E Q fly the eye while held (every key tells the flight's
    /// speed, Shift's own included, as on the page); else, pressed, the arrows pan, with Shift they turn and tilt, +
    /// and - zoom, 0 faces north, eased as on the page (`isard_map::navigation::controls`); whether the camera moves
    pub fn key(&mut self, map: &mut NativeMap<impl NativeBackend>, key: KeyCode, state: ElementState) -> bool {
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

        if map.fly_key(code, down, shift, 1.0) {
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

        map.key(name, shift, false)
    }

    /// The window lost the focus: the flight's keys count as released
    pub fn unfocused(map: &mut NativeMap<impl NativeBackend>) {
        map.stop_flying();
    }
}

#[cfg(all(test, target_vendor = "apple"))]
mod tests {
    use super::*;
    use isard_graphic_engine::renderer::frame::FrameSource;
    use isard_layers::layered_map::frame::ViewFrame;
    use isard_map::camera::Pose;
    use isard_map::navigation::Movement;
    use isard_rhi::metal::frame::Metal;
    use isard_rhi::wgpu::frame::Wgpu;
    use std::time::Duration;

    /// The frames' steps on both maps (the flight, the controls' motions) until neither moves any more
    fn settle(wgpu: &mut NativeMap<Wgpu>, metal: &mut NativeMap<Metal>) {
        for _ in 0..200 {
            let moving = [step(wgpu), step(metal)];

            if moving == [false, false] {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the camera still moving");
    }

    /// A frame's steps on `map` without drawing it; whether its camera still moves
    fn step(map: &mut NativeMap<impl NativeBackend>) -> bool {
        let mut frame = ViewFrame(&mut *map);

        frame.take_results();
        frame.apply_changes();

        let nav = &map.map_view.layered.map.nav;

        nav.flying() || nav.controls_going()
    }

    fn same_camera(wgpu: &NativeMap<Wgpu>, metal: &NativeMap<Metal>, step: &str) {
        let (wgpu, metal) = (wgpu.camera_as_moved(), &metal.map_view.layered.map.nav.camera);
        let pairs = [
            (wgpu.center.x, metal.center.x, "x"),
            (wgpu.center.y, metal.center.y, "y"),
            (wgpu.zoom, metal.zoom, "zoom"),
            (wgpu.pitch, metal.pitch, "pitch"),
            (wgpu.bearing, metal.bearing, "bearing"),
        ];

        for (a, b, what) in pairs {
            assert!(
                (a - b).abs() <= 1e-9 * b.abs().max(1.0),
                "{step}, {what}: wgpu {a}, Metal {b}"
            );
        }
    }

    /// The same events move the camera alike on both backends: a drag, a right drag turning round what it grabbed, a
    /// key's eased move, a wheel's eased notch, a trackpad's scroll
    #[test]
    fn the_controls_move_the_camera_alike_on_both_backends() {
        let mut wgpu = match NativeMap::<Wgpu>::headless((800, 600), 1.0) {
            Ok(map) => map,
            Err(error) => return eprintln!("skipped: no wgpu adapter ({error})"),
        };
        let mut metal = match NativeMap::<Metal>::headless((800, 600), 1.0) {
            Ok(map) => map,
            Err(error) => return eprintln!("skipped: {error}"),
        };

        wgpu.move_to(
            Pose {
                lon: 2.35,
                lat: 48.85,
                zoom: 14.0,
                pitch: 40.0,
                bearing: 10.0,
            },
            Movement::Jump,
        );
        metal.map_view.layered.map.nav.camera = wgpu.camera_as_moved();

        let start = wgpu.camera_as_moved();
        let (mut on_wgpu, mut on_metal) = (Controls::default(), Controls::default());

        macro_rules! both {
            ($controls:ident . $method:ident ($($arg:expr),*)) => {{
                on_wgpu.$method(&mut wgpu, $($arg),*);
                on_metal.$method(&mut metal, $($arg),*);
            }};
        }

        // A drag, held still before its release (no fling: the inertia's speed is the clock's)
        both!(controls.cursor((400.0, 300.0)));
        both!(controls.button(MouseButton::Left, ElementState::Pressed));
        both!(controls.cursor((450.0, 320.0)));
        both!(controls.cursor((500.0, 340.0)));
        std::thread::sleep(Duration::from_millis(60));
        both!(controls.button(MouseButton::Left, ElementState::Released));
        // A right drag turns and tilts
        both!(controls.button(MouseButton::Right, ElementState::Pressed));
        both!(controls.cursor((530.0, 330.0)));
        both!(controls.button(MouseButton::Right, ElementState::Released));
        settle(&mut wgpu, &mut metal);
        same_camera(&wgpu, &metal, "drags");
        let moved = &metal.map_view.layered.map.nav.camera;

        assert!(
            moved.center.distance(start.center) > 1e-6 && (moved.bearing - start.bearing).abs() > 1.0,
            "the drags moved and turned the camera"
        );

        both!(controls.key(KeyCode::ArrowLeft, ElementState::Pressed));
        both!(controls.key(KeyCode::ArrowLeft, ElementState::Released));
        settle(&mut wgpu, &mut metal);
        same_camera(&wgpu, &metal, "key");

        let zoom = metal.map_view.layered.map.nav.camera.zoom;

        both!(controls.wheel(MouseScrollDelta::LineDelta(0.0, 1.0), 2.0));
        settle(&mut wgpu, &mut metal);
        let notch = Scroll::Notches(1.0).pixels() * isard_map::navigation::controls::WHEEL_RATE;

        assert!(
            (metal.map_view.layered.map.nav.camera.zoom - zoom - notch).abs() < 1e-6,
            "a notch zooms about a third of a level"
        );
        same_camera(&wgpu, &metal, "wheel");

        both!(controls.wheel(MouseScrollDelta::PixelDelta((0.0, -12.0).into()), 2.0));
        settle(&mut wgpu, &mut metal);
        same_camera(&wgpu, &metal, "trackpad");
    }
}
