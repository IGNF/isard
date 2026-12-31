//! The mouse, the trackpad and the keys moving the camera, as the SDK's controls do in a browser (the SDK's
//! `map/gestures.ts`,
//! its rates and easings): a drag pans, kept going on release (inertia); a right drag, or a drag with Ctrl or Shift,
//! turns and tilts around what the cursor grabbed; the wheel zooms around the cursor, eased, a trackpad's scroll and
//! pinch directly; a double click zooms in by a level, out with Shift; the trackpad's rotation turns; the keys ease the
//! camera. The events read here, what they do is the
//! map's controls (`drag`, `release`, `wheel`, `key`: `isard_map::navigation::controls`, the same code as the
//! browser's), the inertia and the wheel's easing stepped in the map's frame. The rates are the controls'
//! (`isard_map::navigation::controls`): this file hands over winit's raw values.
//!
//! Two things of the page are not done here. No option of the application puts the camera at street level, though the
//! keys that fly the eye there (W A S D E Q) are read. The system's setting for reduced motion, which the page reads as
//! `prefers-reduced-motion`, is not: the keys always ease the camera.

use super::backend::NativeBackend;
use super::native_map::NativeMap;
use super::picking::is_near;
use isard_map::navigation::controls::Scroll;
use winit::event::{ElementState, MouseButton, MouseScrollDelta};
use winit::keyboard::{Key, KeyCode, ModifiersState, NamedKey};

/// What the pressed button does
#[derive(Clone, Copy, PartialEq)]
enum Drag {
    Pan,
    Rotate,
}

/// Milliseconds between two clicks of a double click at most: the default of macOS's
/// `NSEvent.doubleClickInterval` and of Windows's `GetDoubleClickTime`
const DOUBLE_CLICK_MS: f64 = 500.0;
/// CSS pixels between two taps of a double tap at most, a finger being less precise than a mouse: MapLibre's `MAX_DIST`
/// (`src/ui/handler/tap_recognizer.ts`)
pub const DOUBLE_TAP_TOLERANCE: f64 = 30.0;

/// The click before, which a second one makes a double click
#[derive(Clone, Copy, Default)]
struct LastClick(Option<((f64, f64), f64)>);

impl LastClick {
    /// Whether a click at `at` and `now` (ms) is the second of a double click, `tolerance` from the first at most (CSS
    /// pixels). The next one is then a first click again
    fn is_doubled(&mut self, at: (f64, f64), now: f64, tolerance: f64) -> bool {
        let doubled = self
            .0
            .is_some_and(|(before, time)| now - time <= DOUBLE_CLICK_MS && is_near(before, at, tolerance));

        self.0 = (!doubled).then_some((at, now));

        doubled
    }
}

/// The controls' state between events
#[derive(Default)]
pub struct Controls {
    /// The cursor (CSS pixels)
    cursor: Option<(f64, f64)>,
    modifiers: ModifiersState,
    /// The button that drags the map, and what its drag does
    drag: Option<(MouseButton, Drag)>,
    last_click: LastClick,
}

impl Controls {
    /// The modifier keys changed
    pub fn modifiers(&mut self, modifiers: ModifiersState) {
        self.modifiers = modifiers;
    }

    /// Whether a key pressed now is a shortcut of the system or the application, not the map's: with Ctrl, Alt or
    /// Command
    pub fn is_shortcut(&self) -> bool {
        self.modifiers.control_key() || self.modifiers.alt_key() || self.modifiers.super_key()
    }

    /// A button pressed or released at the cursor. Any button drags, as on the page; another one pressed or released
    /// meanwhile changes nothing
    pub fn button(&mut self, map: &mut NativeMap<impl NativeBackend>, button: MouseButton, state: ElementState) {
        let Some((x, y)) = self.cursor else {
            return;
        };

        match state {
            ElementState::Pressed => {
                if self.drag.is_some() {
                    return;
                }

                let rotate = button == MouseButton::Right || self.modifiers.control_key() || self.modifiers.shift_key();

                // A turn goes around what the cursor grabbed (a roof, the relief)
                if rotate {
                    map.set_pivot(x, y);
                } else {
                    map.clear_pivot();
                }
                self.drag = Some((button, if rotate { Drag::Rotate } else { Drag::Pan }));
                // Grabbing the map stops what was moving it
                map.grab();
            }
            ElementState::Released => match self.drag.take_if(|(held, _)| *held == button) {
                Some((_, Drag::Rotate)) => map.clear_pivot(),
                Some((_, Drag::Pan)) => {
                    map.release(x, y);
                }
                None => {}
            },
        }
    }

    /// Where the cursor is (CSS pixels), the corner before it first moved
    pub fn cursor_at(&self) -> (f64, f64) {
        self.cursor.unwrap_or_default()
    }

    /// Whether a button drags the map: `button`, or any for none
    pub fn is_dragging(&self, button: Option<MouseButton>) -> bool {
        self.drag
            .is_some_and(|(held, _)| button.is_none_or(|button| button == held))
    }

    /// A click at `at` (CSS pixels) and `now` (ms), the mouse's or a finger's: what held the map lets it go without
    /// inertia, and the second of a double click zooms around it, `tolerance` from the first at most
    pub fn click(&mut self, map: &mut NativeMap<impl NativeBackend>, at: (f64, f64), now: f64, tolerance: f64) {
        if let Some((_, Drag::Rotate)) = self.drag.take() {
            map.clear_pivot();
        }

        if self.last_click.is_doubled(at, now, tolerance) {
            let levels = if self.modifiers.shift_key() { -1.0 } else { 1.0 };

            map.zoom_by(levels, at.0, at.1);
        }
    }

    /// The cursor moved (CSS pixels); whether the camera moved
    pub fn cursor(&mut self, map: &mut NativeMap<impl NativeBackend>, (x, y): (f64, f64)) -> bool {
        let last = self.cursor.replace((x, y));
        let (Some((_, drag)), Some((x0, y0))) = (self.drag, last) else {
            return false;
        };
        let (dx, dy) = (x - x0, y - y0);

        match drag {
            Drag::Rotate => map.turn(dx, dy),
            Drag::Pan => map.drag(x0, y0, x, y),
        }

        true
    }

    /// The wheel or a trackpad's scroll (`scale`: the screen's scale factor, by which winit multiplied the
    /// trackpad's points)
    pub fn wheel(&mut self, map: &mut NativeMap<impl NativeBackend>, delta: MouseScrollDelta, scale: f64) {
        let Some(at) = self.cursor else {
            return;
        };
        // Positive down (zooming out) as a browser's `deltaY`, winit's up
        let scroll = match delta {
            MouseScrollDelta::LineDelta(_, y) => Scroll::Notches(-f64::from(y)),
            MouseScrollDelta::PixelDelta(p) => Scroll::Pixels(-p.y / scale),
        };

        map.wheel(scroll, at.0, at.1);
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
    /// and - zoom, 0 faces north, eased as on the page (`isard_map::navigation::controls`); whether the camera moves.
    /// The flight's keys are read by their place on the keyboard (`code`), the others by what they write (`key`), as on
    /// the page: `-` is where the keyboard's layout has it. With Ctrl, Alt or Command, a key is a shortcut, not the map's
    pub fn key(
        &mut self,
        map: &mut NativeMap<impl NativeBackend>,
        (code, key): (KeyCode, &Key),
        state: ElementState,
    ) -> bool {
        let down = state == ElementState::Pressed;
        // Shift's own event comes before the modifiers' change
        let shift = match code {
            KeyCode::ShiftLeft | KeyCode::ShiftRight => down,
            _ => self.modifiers.shift_key(),
        };

        if down && self.is_shortcut() {
            return false;
        }

        // As the DOM's `KeyboardEvent.code` names them
        let code = match code {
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

        if map.fly_key(code, down, shift) {
            return true;
        }
        if !down {
            return false;
        }
        // As the DOM's `KeyboardEvent.key` names them
        let name = match key {
            Key::Named(NamedKey::ArrowLeft) => "ArrowLeft",
            Key::Named(NamedKey::ArrowRight) => "ArrowRight",
            Key::Named(NamedKey::ArrowUp) => "ArrowUp",
            Key::Named(NamedKey::ArrowDown) => "ArrowDown",
            Key::Character(written) => written.as_str(),
            _ => return false,
        };

        // Reduced motion: not read from the system
        map.key(name, shift, false)
    }

    /// The window lost the focus: the flight's keys count as released
    pub fn unfocused(map: &mut NativeMap<impl NativeBackend>) {
        map.stop_flying();
    }
}

#[cfg(test)]
mod tests {
    use super::super::picking::CLICK_TOLERANCE;
    use super::*;
    use isard_graphic_engine::renderer::frame::FrameSource;
    use isard_layers::layered_map::frame::ViewFrame;
    use isard_map::camera::Pose;
    use isard_map::navigation::Movement;
    use isard_map::navigation::controls::Finger;
    use isard_rhi::wgpu::frame::Wgpu;
    use std::time::Duration;

    /// Where the camera is after each step of `gestures`: its center (Mercator), zoom, pitch, bearing. Recorded on 26
    /// December 2026 from the engine the application drew through on wgpu until then (commit 6a4e07431, `Engine`), given
    /// the same events
    const RECORDED: [(&str, [f64; 5]); 7] = [
        (
            "drags",
            [0.506_517_502_071_765_7, 0.344_048_360_400_371_2, 14.0, 44.0, -2.0],
        ),
        (
            "key",
            [0.506_505_588_404_718_5, 0.344_048_776_434_791_9, 14.0, 44.0, -2.0],
        ),
        (
            "wheel",
            [0.506_508_690_702_065, 0.344_049_653_513_076_04, 14.33, 44.0, -2.0],
        ),
        (
            "trackpad",
            [0.506_508_522_203_218_5, 0.344_049_605_875_257_2, 14.31, 44.0, -2.0],
        ),
        (
            "a finger parting",
            [
                0.506_509_395_845_159_1,
                0.344_049_575_367_008_36,
                14.447_503_523_749_937,
                44.0,
                -2.0,
            ],
        ),
        (
            "the other turning",
            [
                0.506_508_091_880_542_4,
                0.344_048_052_477_501_6,
                14.642_241_420_182_343,
                44.0,
                -8.842_773_412_630_89,
            ],
        ),
        (
            "both moved up",
            [
                0.506_508_256_055_488,
                0.344_049_107_771_587_1,
                14.649_419_066_670_877,
                44.0,
                -14.553_366_550_130_477,
            ],
        ),
    ];

    /// The frames' steps on `map` (the flight, the controls' motions), without drawing it, until it moves no more
    fn settle(map: &mut NativeMap<impl NativeBackend>) {
        for _ in 0..200 {
            let mut frame = ViewFrame::new(&mut *map);

            frame.take_results();
            frame.apply_changes();

            let nav = &map.map_view.layered.map.nav;

            if !nav.flying() && !nav.controls_going() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the camera still moving");
    }

    /// The map of 800 by 600 CSS pixels at `ratio` device pixels each goes where `RECORDED` says: a drag then a right
    /// drag turning round what it grabbed, a key's eased move, a wheel's eased notch, a trackpad's scroll, two fingers
    fn gestures<B: NativeBackend>(ratio: f64) {
        let size = ((800.0 * ratio) as u32, (600.0 * ratio) as u32);
        let mut map = match NativeMap::<B>::headless(size, ratio) {
            Ok(map) => map,
            Err(error) => return crate::app::adapter::no_adapter(&error),
        };
        let mut controls = Controls::default();
        let mut recorded = RECORDED.iter();
        let mut check = |map: &mut NativeMap<B>| {
            settle(map);

            let (step, expected) = recorded.next().expect("a step recorded");
            let camera = map.camera_as_moved();
            let pose = [
                camera.center.x,
                camera.center.y,
                camera.zoom,
                camera.pitch,
                camera.bearing,
            ];

            for (value, expected) in pose.iter().zip(expected) {
                assert!(
                    (value - expected).abs() <= 1e-9 * expected.abs().max(1.0),
                    "{step}: {pose:?}, recorded {expected}"
                );
            }
        };

        map.move_to(
            Pose {
                lon: 2.35,
                lat: 48.85,
                zoom: 14.0,
                pitch: 40.0,
                bearing: 10.0,
            },
            Movement::Jump,
        );

        // A drag, held still before its release (no fling: the inertia's speed is the clock's)
        controls.cursor(&mut map, (400.0, 300.0));
        controls.button(&mut map, MouseButton::Left, ElementState::Pressed);
        controls.cursor(&mut map, (450.0, 320.0));
        controls.cursor(&mut map, (500.0, 340.0));
        std::thread::sleep(Duration::from_millis(60));
        controls.button(&mut map, MouseButton::Left, ElementState::Released);
        // A right drag turns and tilts
        controls.button(&mut map, MouseButton::Right, ElementState::Pressed);
        controls.cursor(&mut map, (530.0, 330.0));
        controls.button(&mut map, MouseButton::Right, ElementState::Released);
        check(&mut map);

        let left = (KeyCode::ArrowLeft, &Key::Named(NamedKey::ArrowLeft));

        controls.key(&mut map, left, ElementState::Pressed);
        controls.key(&mut map, left, ElementState::Released);
        check(&mut map);

        controls.wheel(&mut map, MouseScrollDelta::LineDelta(0.0, 1.0), 2.0);
        check(&mut map);
        controls.wheel(&mut map, MouseScrollDelta::PixelDelta((0.0, -12.0).into()), 2.0);
        check(&mut map);

        let finger = |x: f64, y: f64, moved: (f64, f64)| Finger {
            at: glam::DVec2::new(x, y),
            moved: moved.into(),
        };

        map.two_fingers(
            finger(300.0, 300.0, (-20.0, 0.0)),
            glam::DVec2::new(280.0, 300.0),
            finger(500.0, 300.0, (0.0, 0.0)),
        );
        check(&mut map);
        map.two_fingers(
            finger(500.0, 300.0, (30.0, 30.0)),
            glam::DVec2::new(530.0, 330.0),
            finger(280.0, 300.0, (-20.0, 0.0)),
        );
        check(&mut map);
        map.two_fingers(
            finger(300.0, 300.0, (0.0, -20.0)),
            glam::DVec2::new(300.0, 280.0),
            finger(500.0, 300.0, (0.0, -20.0)),
        );
        check(&mut map);
    }

    #[test]
    fn a_drag_ends_with_its_own_button() {
        let mut map = match NativeMap::<Wgpu>::headless((800, 600), 1.0) {
            Ok(map) => map,
            Err(error) => return crate::app::adapter::no_adapter(&error),
        };
        let mut controls = Controls::default();

        controls.cursor(&mut map, (400.0, 300.0));
        controls.button(&mut map, MouseButton::Left, ElementState::Pressed);
        // The right button pressed and released while the left one drags
        controls.button(&mut map, MouseButton::Right, ElementState::Pressed);
        controls.button(&mut map, MouseButton::Right, ElementState::Released);
        assert!(controls.cursor(&mut map, (410.0, 300.0)), "still dragged");
        controls.button(&mut map, MouseButton::Left, ElementState::Released);
        assert!(!controls.cursor(&mut map, (420.0, 300.0)), "dropped");
    }

    #[test]
    fn two_clicks_close_in_time_and_place_are_a_double_click() {
        let mut last = LastClick::default();

        assert!(!last.is_doubled((10.0, 10.0), 0.0, CLICK_TOLERANCE));
        assert!(last.is_doubled((12.0, 10.0), 300.0, CLICK_TOLERANCE));
        // A third one starts again
        assert!(!last.is_doubled((12.0, 10.0), 500.0, CLICK_TOLERANCE));
        // Too late, then too far
        assert!(!last.is_doubled((12.0, 10.0), 1100.0, CLICK_TOLERANCE));
        assert!(!last.is_doubled((20.0, 10.0), 1200.0, CLICK_TOLERANCE));
    }

    #[test]
    fn two_taps_of_a_finger_may_land_further_apart() {
        let mut last = LastClick::default();

        assert!(!last.is_doubled((10.0, 10.0), 0.0, DOUBLE_TAP_TOLERANCE));
        assert!(last.is_doubled((30.0, 20.0), 300.0, DOUBLE_TAP_TOLERANCE));
        assert!(!last.is_doubled((10.0, 10.0), 1000.0, DOUBLE_TAP_TOLERANCE));
        assert!(!last.is_doubled((50.0, 10.0), 1300.0, DOUBLE_TAP_TOLERANCE));
    }

    #[test]
    fn a_double_click_zooms_by_a_level_and_with_shift_out() {
        let mut map = match NativeMap::<Wgpu>::headless((800, 600), 1.0) {
            Ok(map) => map,
            Err(error) => return crate::app::adapter::no_adapter(&error),
        };
        let mut controls = Controls::default();
        let zoom = map.camera_as_moved().zoom;

        controls.click(&mut map, (400.0, 300.0), 0.0, CLICK_TOLERANCE);
        settle(&mut map);
        assert!((map.camera_as_moved().zoom - zoom).abs() < 1e-9, "one click");

        controls.click(&mut map, (400.0, 300.0), 200.0, CLICK_TOLERANCE);
        settle(&mut map);
        assert!((map.camera_as_moved().zoom - zoom - 1.0).abs() < 1e-6);

        controls.modifiers(ModifiersState::SHIFT);
        controls.click(&mut map, (400.0, 300.0), 2000.0, CLICK_TOLERANCE);
        controls.click(&mut map, (400.0, 300.0), 2200.0, CLICK_TOLERANCE);
        settle(&mut map);
        assert!((map.camera_as_moved().zoom - zoom).abs() < 1e-6);
    }

    #[test]
    fn a_key_is_what_it_writes() {
        let mut map = match NativeMap::<Wgpu>::headless((800, 600), 1.0) {
            Ok(map) => map,
            Err(error) => return crate::app::adapter::no_adapter(&error),
        };
        let mut controls = Controls::default();
        let written = |text: &str| Key::Character(text.into());

        // A French keyboard: - is on the 6 of an American one, and its 0's place writes à
        assert!(controls.key(&mut map, (KeyCode::Digit6, &written("-")), ElementState::Pressed));
        assert!(!controls.key(&mut map, (KeyCode::Digit0, &written("à")), ElementState::Pressed));
        // Command and 0: a shortcut
        controls.modifiers(ModifiersState::SUPER);
        assert!(!controls.key(&mut map, (KeyCode::Digit0, &written("0")), ElementState::Pressed));
    }

    #[test]
    fn the_gestures_move_the_camera_as_recorded_on_wgpu() {
        gestures::<Wgpu>(1.0);
    }

    #[test]
    fn the_gestures_move_the_camera_as_recorded_with_two_device_pixels_a_css_pixel() {
        gestures::<Wgpu>(2.0);
    }

    #[cfg(target_vendor = "apple")]
    #[test]
    fn the_gestures_move_the_camera_as_recorded_on_metal() {
        gestures::<isard_rhi::metal::frame::Metal>(1.0);
    }
}
