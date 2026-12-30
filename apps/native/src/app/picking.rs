//! What is under the pointer, as the page's 'hoverfeature' and 'click' find it (`map/hover-pick.ts`): the map asked
//! at once whatever draws it (`NativeMap::request_pick`), the answer taken on a later frame, once the GPU is done. The
//! feature hovered is printed when it changes, the one clicked on each click, as the application prints what it
//! reports: its layer, and for a vector tile's feature its style layer, source layer and properties.

use super::backend::NativeBackend;
use super::native_map::{NativeMap, PickAnswer};
use isard_data::features::PropertyValue;
use isard_graphic_engine::renderer::picking::Hit;
use isard_layers::lidar::layer::PointCloudLayer;
use isard_layers::vector_tiles::drawn::VectorLayer;
use std::time::{Duration, Instant};

/// How long a picking waits for its answer (usually a frame or two), however often the event loop turns meanwhile
const GIVE_UP: Duration = Duration::from_secs(2);
/// How soon an awaited answer is looked for again: a frame at 60 Hz, as the page polls once a frame
pub const POLL: Duration = Duration::from_millis(16);
/// CSS pixels the pointer may move away from its press for a click (the page's `CLICK_TOLERANCE`)
pub const CLICK_TOLERANCE: f64 = 4.0;

/// A picking request awaited: its number and when it was asked
#[derive(Clone, Copy)]
struct Awaited {
    id: u32,
    asked: Instant,
}

/// The left button or a finger held down
#[derive(Clone, Copy)]
struct Press {
    /// Where it went down (CSS pixels)
    from: (f64, f64),
    /// It went too far from there, or another finger joined it: no click any more, even if it comes back
    moved: bool,
}

impl Press {
    /// The pointer is at `at`
    fn follow(&mut self, at: (f64, f64)) {
        self.moved |= !is_near(self.from, at, CLICK_TOLERANCE);
    }
}

/// The hover's and the clicks' picking of the map
#[derive(Default)]
pub struct Picking {
    /// The hover's latest request (a new one replaces it), and the feature hovered last
    hover: Option<Awaited>,
    hovered: Option<Hit>,
    /// The click's request
    click: Option<Awaited>,
    pressed: Option<Press>,
}

impl Picking {
    /// The pointer hovers `at` (CSS pixels), nothing held: what is under it is asked
    pub fn hover(&mut self, map: &mut NativeMap<impl NativeBackend>, at: (f64, f64)) {
        self.hover = Some(ask(map, at));
    }

    /// The pointer left the window: nothing is hovered, and what it comes back over is told again
    pub fn leave(&mut self) {
        (self.hover, self.hovered) = (None, None);
    }

    /// The left button or a finger went down at `at` (CSS pixels); `alone`: no other finger is on the map
    pub fn press(&mut self, at: (f64, f64), alone: bool) {
        self.pressed = Some(Press {
            from: at,
            moved: !alone,
        });
    }

    /// What is held moved to `at` (CSS pixels)
    pub fn follow(&mut self, at: (f64, f64)) {
        if let Some(press) = &mut self.pressed {
            press.follow(at);
        }
    }

    /// The left button or the last finger went up at `at` (CSS pixels): what is under it is asked if it is a click.
    /// Whether it is
    pub fn release(&mut self, map: &mut NativeMap<impl NativeBackend>, at: (f64, f64)) -> bool {
        self.follow(at);

        let is_click = self.pressed.take().is_some_and(|press| !press.moved);

        if is_click {
            self.click = Some(ask(map, at));
        }

        is_click
    }

    /// The system took the gesture back: no click
    pub fn cancel(&mut self) {
        self.pressed = None;
    }

    /// The answers come in taken and printed; whether one is still awaited (to be looked for again after `POLL`)
    pub fn update(&mut self, map: &mut NativeMap<impl NativeBackend>) -> bool {
        if let Some(PickAnswer { hit, .. }) = answer(map, &mut self.hover)
            && hit != self.hovered
        {
            self.hovered = hit;
            if let Some(hit) = hit {
                eprintln!("isard-native: hover: {}", describe(map, hit));
            }
        }
        if let Some(PickAnswer { hit, .. }) = answer(map, &mut self.click) {
            eprintln!(
                "isard-native: click: {}",
                hit.map_or_else(|| "nothing".to_owned(), |hit| describe(map, hit))
            );
        }

        self.hover.is_some() || self.click.is_some()
    }
}

/// Whether two places are within `tolerance` of each other (CSS pixels)
pub fn is_near(a: (f64, f64), b: (f64, f64), tolerance: f64) -> bool {
    (b.0 - a.0).hypot(b.1 - a.1) <= tolerance
}

/// What is under `at` (CSS pixels) on `map`, as printed, the answer awaited after a frame drawn by `frame` each time
/// (`--pick` with `--screenshot`, once the map has loaded)
///
/// # Errors
///
/// `frame`'s
pub fn pick_once<B: NativeBackend>(
    map: &mut NativeMap<B>,
    at: (f64, f64),
    mut frame: impl FnMut(&mut NativeMap<B>) -> Result<(), String>,
) -> Result<String, String> {
    let mut awaited = Some(ask(map, at));

    loop {
        frame(map)?;
        if let Some(PickAnswer { hit, .. }) = answer(map, &mut awaited) {
            return Ok(hit.map_or_else(|| "nothing".to_owned(), |hit| describe(map, hit)));
        }
        std::thread::sleep(POLL);
    }
}

/// What is under `at` asked of `map`
fn ask(map: &mut NativeMap<impl NativeBackend>, (x, y): (f64, f64)) -> Awaited {
    Awaited {
        id: map.request_pick((x, y), 0.0, None),
        asked: Instant::now(),
    }
}

/// The answer to `awaited` once there (then no longer awaited), or given up after `GIVE_UP` (an answer that
/// never comes: nothing); none while neither, or nothing awaited
fn answer(map: &mut NativeMap<impl NativeBackend>, awaited: &mut Option<Awaited>) -> Option<PickAnswer> {
    let request = awaited.as_ref()?;
    let answer = map.take_pick(request.id);

    if answer.is_none() && request.asked.elapsed() < GIVE_UP {
        return None;
    }
    *awaited = None;

    Some(answer.unwrap_or(PickAnswer {
        hit: None,
        lon_lat: None,
    }))
}

/// A feature picked, as printed: its layer, its index and its node (a tile, a cloud's node); a vector tile's, its style
/// layer, source layer and properties
fn describe(map: &mut NativeMap<impl NativeBackend>, hit: Hit) -> String {
    let Hit { layer, node, index } = hit;
    let Some(node) = node else {
        return format!("layer {layer}, feature {index}");
    };

    let (_, layers) = map.vector_tiles();

    if layers.layer_of::<PointCloudLayer>(layer).is_some() {
        return format!("layer {layer}, point {index} of node {node}");
    }

    let Some(vectors) = layers.layer_of::<VectorLayer>(layer) else {
        return format!("layer {layer}, feature {index} of node {node}");
    };

    match vectors.feature(node, index) {
        Ok(Some((sublayer, feature))) => {
            let properties: Vec<String> = feature
                .properties
                .iter()
                .map(|(key, value)| match value {
                    PropertyValue::Text(text) => format!("{key}={text:?}"),
                    PropertyValue::Number(number) => format!("{key}={number}"),
                    PropertyValue::Bool(flag) => format!("{key}={flag}"),
                    PropertyValue::Null => format!("{key}=null"),
                })
                .collect();

            format!(
                "layer {layer}, style layer {sublayer}, {}: {}",
                feature.source_layer,
                properties.join(", ")
            )
        }
        Ok(None) => format!("layer {layer}, a tile let go since"),
        Err(error) => format!("layer {layer}, tile {node}: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether a press at (10, 10) that goes through `path` is still a click
    fn is_click(path: &[(f64, f64)]) -> bool {
        let mut press = Press {
            from: (10.0, 10.0),
            moved: false,
        };

        for &at in path {
            press.follow(at);
        }

        !press.moved
    }

    #[test]
    fn a_press_that_stays_within_four_pixels_is_a_click() {
        assert!(is_click(&[]));
        assert!(is_click(&[(12.0, 13.0), (10.0, 10.0)]));
        assert!(!is_click(&[(13.0, 13.0)]));
        // A drag that comes back
        assert!(!is_click(&[(60.0, 10.0), (10.0, 10.0)]));
    }

    #[test]
    fn a_finger_s_tap_picks_and_two_fingers_do_not() {
        let mut map = match NativeMap::<isard_rhi::wgpu::frame::Wgpu>::headless((800, 600), 1.0) {
            Ok(map) => map,
            Err(error) => return crate::app::adapter::no_adapter(&error),
        };
        let mut picking = Picking::default();

        picking.press((400.0, 300.0), true);
        assert!(picking.release(&mut map, (401.0, 300.0)));
        assert!(picking.click.is_some());

        picking.press((400.0, 300.0), true);
        picking.press((500.0, 300.0), false);
        assert!(!picking.release(&mut map, (500.0, 300.0)));

        picking.press((400.0, 300.0), true);
        picking.cancel();
        assert!(!picking.release(&mut map, (400.0, 300.0)));
    }
}
