//! The camera moved by the controls (`crate::app::controls`): the navigation's calls
//! (`isard_map::navigation::Navigation`) with the map's surfaces, the relief and what was drawn, and the host's clock

use super::NativeMap;
use crate::app::backend::NativeBackend;
use isard_map::navigation::controls::{Finger, Key, Scroll};
use isard_map::navigation::{Navigation, Surfaces};

impl<B: NativeBackend> NativeMap<B> {
    /// Runs `f` on the camera's navigation with the map's surfaces (the relief, what was drawn)
    fn navigate<R>(&mut self, f: impl FnOnce(&mut Navigation, Surfaces) -> R) -> R {
        let (relief, probes) = (relief!(self), probes!(self, Some(&mut self.map_view.probe)));

        f(&mut self.map_view.layered.map.nav, (&relief, &probes))
    }

    /// The map grabbed (a press): what moved by itself stops
    pub fn grab(&mut self) {
        self.map_view.layered.map.nav.start_gesture();
    }

    /// The drag panned from a screen point to another (CSS pixels)
    pub fn drag(&mut self, x0: f64, y0: f64, x1: f64, y1: f64) {
        let now = isard_system::platform::now();

        self.navigate(|nav, surfaces| nav.drag(surfaces, now, glam::DVec2::new(x0, y0), glam::DVec2::new(x1, y1)));
    }

    /// The drag released at a screen point: the pan kept going (inertia); whether it goes on
    pub fn release(&mut self, x: f64, y: f64) -> bool {
        let going = self
            .map_view
            .layered
            .map
            .nav
            .release(isard_system::platform::now(), glam::DVec2::new(x, y));

        if going {
            (self.map_view.redraw)();
        }
        going
    }

    /// A wheel's scroll around a screen point, at `speed`
    pub fn wheel(&mut self, scroll: Scroll, x: f64, y: f64, speed: f64) {
        self.navigate(|nav, surfaces| nav.wheel(surfaces, scroll, glam::DVec2::new(x, y), speed));
        (self.map_view.redraw)();
    }

    /// A drag with the right button (or Ctrl, Shift) of `dx`, `dy` CSS pixels at `speed`: the camera turns and tilts
    pub fn turn(&mut self, dx: f64, dy: f64, speed: f64) {
        self.navigate(|nav, surfaces| nav.turn(surfaces, glam::DVec2::new(dx, dy), speed));
    }

    /// Zooms by `delta` levels around a screen point at once
    pub fn zoom_at(&mut self, delta: f64, x: f64, y: f64) {
        self.navigate(|nav, surfaces| nav.zoom_at(surfaces, delta, glam::DVec2::new(x, y)));
    }

    /// Zooms by `levels` around a screen point, eased over the next frames
    pub fn zoom_by(&mut self, levels: f64, x: f64, y: f64) {
        self.map_view.layered.map.nav.zoom_by(levels, glam::DVec2::new(x, y));
        (self.map_view.redraw)();
    }

    /// Turns and tilts (degrees), around the pivot if one is set
    pub fn rotate(&mut self, bearing: f64, pitch: f64) {
        self.map_view.layered.map.nav.rotate(bearing, pitch);
    }

    /// The turns go around what is drawn under a screen point; whether something is
    pub fn set_pivot(&mut self, x: f64, y: f64) -> bool {
        self.navigate(|nav, surfaces| nav.set_pivot(surfaces, x, y))
    }

    /// The turns go around the screen center again
    pub fn clear_pivot(&mut self) {
        self.map_view.layered.map.nav.clear_pivot();
    }

    /// A key pressed (`KeyboardEvent.key`); whether it is one of the map's
    pub fn key(&mut self, name: &str, shift: bool, reduced: bool) -> bool {
        let Some(key) = Key::named(name) else {
            return false;
        };
        let now = isard_system::platform::now();

        self.navigate(|nav, surfaces| nav.key(surfaces, key, (shift, reduced), now));
        (self.map_view.redraw)();
        true
    }

    /// A key pressed or released (`KeyboardEvent.code`) at the flight's speed, faster with Shift; whether it is one of
    /// the flight's and the camera at street level
    pub fn fly_key(&mut self, code: &str, down: bool, shift: bool, speed: f64) -> bool {
        if !self.map_view.layered.map.nav.fly_key(code, down, shift, speed) {
            return false;
        }
        (self.map_view.redraw)();
        true
    }

    /// The flight's keys all released (the window lost the focus)
    pub fn stop_flying(&mut self) {
        self.map_view.layered.map.nav.stop_flying();
    }

    /// Two fingers on the map, `finger` moved to `at`: they tilt it moving up or down together, else zoom as they part
    /// and turn as they turn
    pub fn two_fingers(&mut self, finger: Finger, at: glam::DVec2, other: Finger) {
        self.navigate(|nav, surfaces| nav.two_fingers(surfaces, finger, at, other, 1.0));
    }
}
