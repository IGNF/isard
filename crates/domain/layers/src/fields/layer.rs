//! A flow layer: the particles of a field of velocities (`isard_graphic_engine::scene::flow`) stepped in the map's
//! view, their trails drawn (`isard_graphic_engine::renderer::flow`): wind maps, currents, the wind of the streets.
//!
//! Its fields are a model's hours: the field shown at its time is the mix of the two around it. Two are on the GPU, the
//! one before the time shown and the one after; when the time passes the second, it becomes the first, and only the new
//! second is sent. Its time is its own, or the map's (`clock`). While
//! it plays, its host steps it in each frame it draws (`advance`), by the time since the frame before.

use super::wind::{FlowField, TimedField};
use crate::maplibre_style::color::parse_css_color;
use glam::DVec4;
use isard_geodesy::crs;
use isard_graphic_engine::renderer::flow::Trails;
use isard_graphic_engine::renderer::graph::Layering;
use isard_graphic_engine::renderer::graph::Listed;
use isard_graphic_engine::scene::flow::Spawn;
use isard_map::camera::Camera;
use isard_map::map::layer::FrameScene;
use isard_map::time::steps;
use isard_rhi::memory::Gpu;
use serde::Deserialize;

/// The look of the trails
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(isard_api, api(interface))]
pub struct FlowStyle {
    /// The colors of the speeds (m/s), linear between them, up to 8 (default from calm blue to storm red)
    #[cfg_attr(isard_api, api(ts = "Ramp"))]
    pub colors: Vec<(f64, String)>,
    /// Width of a trail, CSS pixels (default 1.5)
    pub width: f32,
    /// 0 to 1 (default 0.9)
    pub opacity: f32,
    /// Metres over the ground (default 0)
    pub height: f32,
    /// Speed on screen: pixels a second for 10 m/s, whatever the zoom (default 60)
    pub speed: f64,
    /// Particles moving for each 100 × 100 CSS pixels of the view, the screen as dense at any zoom (default 60; at most
    /// `particles`)
    pub density: f64,
}

/// The particles of a flow layer when none are said: what the default density (60 for 100 × 100 CSS pixels) shows on a
/// screen of some 2.7 million CSS pixels, four rows of the trails' table
pub const PARTICLES: usize = 16_384;
/// The positions a trail keeps when none are said: the longer, the more memory and vertices a particle takes
pub const TRAIL: usize = 24;

/// Wind speeds (m/s) from calm to storm
const COLORS: [(f64, &str); 8] = [
    (0.0, "#3a6fb0"),
    (4.0, "#4fa3c7"),
    (8.0, "#7fc79a"),
    (12.0, "#d6e27a"),
    (16.0, "#f6c14e"),
    (22.0, "#ef7d3c"),
    (30.0, "#d2374a"),
    (40.0, "#8e1f5c"),
];

impl Default for FlowStyle {
    fn default() -> Self {
        Self {
            colors: COLORS.iter().map(|&(speed, color)| (speed, color.into())).collect(),
            width: 1.5,
            opacity: 0.9,
            height: 0.0,
            speed: 60.0,
            density: 60.0,
        }
    }
}

impl FlowStyle {
    /// A style as the page gives it (JSON), its fields left out at their defaults
    ///
    /// # Errors
    ///
    /// When it is not such an object
    pub fn from_json(json: &str) -> Result<Self, String> {
        crate::style_json::read(json).map_err(|e| format!("a flow layer's style: {e}"))
    }

    /// The speeds of its colors, and the colors (RGBA 0-1, one after the other): 8 at most
    ///
    /// # Errors
    ///
    /// One of them is not a CSS color
    pub fn speeds_and_colors(&self) -> Result<(Vec<f32>, Vec<f32>), String> {
        let stops = &self.colors[..self.colors.len().min(8)];
        let speeds = stops.iter().map(|&(speed, _)| speed as f32).collect();
        let mut colors = Vec::with_capacity(stops.len() * 4);

        for (_, color) in stops {
            let rgba = parse_css_color(color)
                .ok_or_else(|| format!("a flow layer's colors: \"{color}\" is not a CSS color"))?;

            colors.extend(rgba.0.map(|channel| channel as f32));
        }

        Ok((speeds, colors))
    }
}

/// A flow layer: its fields at their times, the time it shows, its particles and their trails in the GPU's memory
pub struct FlowLayer {
    /// Its field, particles, style and trails
    pub trails: Trails,
    /// Its fields sorted by time, and their times
    fields: Vec<TimedField>,
    times: Vec<f64>,
    /// The time shown (milliseconds since 1970); none: its first field's
    time: Option<f64>,
    /// It shows the map's time, rather than its own
    pub clock: bool,
    /// Its particles move, a step each frame
    playing: bool,
    /// The frame's time of its last step (ms), none before the first since it plays
    last_step: Option<f64>,
    /// The fields on the GPU (indexes of `fields`): the field, and the next one mixed in
    shown: Option<(usize, Option<usize>)>,
}

impl FlowLayer {
    /// A layer of `particles` particles (rounded up to whole rows of the trails' table) with trails of `slots`
    /// positions, in `gpu`'s memory, without fields yet
    ///
    /// # Errors
    ///
    /// When the trails need a table past the GPU's largest texture
    pub fn new(gpu: &dyn Gpu, particles: usize, slots: usize) -> Result<Self, String> {
        let mut layer = Self {
            trails: Trails::new(gpu, particles, slots, crs::mercator)?,
            fields: Vec::new(),
            times: Vec::new(),
            time: None,
            clock: false,
            playing: false,
            last_step: None,
            shown: None,
        };

        layer.set_style(&FlowStyle::default())?;

        Ok(layer)
    }

    /// New fields at their times (a model's hours, sorted here; one field alone at time 0; none: no trails):
    /// on another grid, the trails start again
    pub fn set_fields(&mut self, mut fields: Vec<TimedField>) {
        fields.sort_by(|a, b| a.time.total_cmp(&b.time));
        self.times = fields.iter().map(|f| f.time).collect();
        self.fields = fields;
        self.shown = None;
        if self.fields.is_empty() {
            self.trails.set_field((0, 0), (Vec::new(), Vec::new()), &[0.0; 4]);
        }
        self.show();
    }

    /// The time the fields are mixed at (milliseconds since 1970): between two of the model's hours, the field goes
    /// linearly from one to the other (before the first and after the last, theirs); None: the first field's. The
    /// particles go on
    pub fn set_time(&mut self, time: Option<f64>) {
        self.time = time;
        self.show();
    }

    /// The map's time: the layer's if it follows the map's clock
    pub fn set_map_time(&mut self, time: f64) {
        if self.clock {
            self.set_time(Some(time));
        }
    }

    /// Whether its particles move
    #[must_use]
    pub fn playing(&self) -> bool {
        self.playing
    }

    /// Its particles move from the next frame on, or stop where they are
    pub fn set_playing(&mut self, playing: bool) {
        self.playing = playing;
        self.last_step = None;
    }

    /// The look of its trails
    ///
    /// # Errors
    ///
    /// When one of its colors is not a CSS color: the look stays as it was
    pub fn set_style(&mut self, style: &FlowStyle) -> Result<(), String> {
        let (speeds, colors) = style.speeds_and_colors()?;

        self.trails.flow.set_style(
            &speeds,
            &colors,
            [style.width, style.opacity, style.height],
            style.speed,
            style.density,
        );

        Ok(())
    }

    /// Two fields on one grid mixed by weights of any value (the flows of a wind of 1 m/s towards the east and the
    /// north: a wind's `u` and `v` as weights, `set_weights`) in place of fields at times
    pub fn set_basis(&mut self, east: FlowField, north: FlowField) {
        self.fields.clear();
        self.times.clear();
        self.shown = None;
        self.trails
            .set_field((east.width, east.height), (east.u, east.v), &east.bounds);
        self.trails.flow.set_next(north.u, north.v);
    }

    /// The weights of a basis (`set_basis`): its velocity `a` times the first field plus `b` times the second
    pub fn set_weights(&mut self, a: f64, b: f64) {
        self.trails.flow.set_weights(a, b);
    }

    /// Moves the particles by `seconds` at once, in what `camera` sees (a still image after so many steps); whether
    /// they moved (none in view, or no field: the map need not be drawn again)
    pub fn step(&mut self, gpu: &dyn Gpu, seconds: f64, camera: &Camera) -> bool {
        self.trails.step(gpu, seconds, &spawn(camera, camera.view_bounds()))
    }

    /// Its step in a frame at `now` (ms, the host's clock) while it plays, by the time since its last one (a 60th of a
    /// second the first time); whether it asks for another frame: it plays and its field carries particles in view
    /// (none: nothing moves until the view or the field changes, the map idles)
    pub fn advance(&mut self, gpu: &dyn Gpu, now: f64, camera: &Camera) -> bool {
        if !self.playing {
            return false;
        }

        let seconds = self.last_step.map_or(1.0 / 60.0, |last| (now - last) / 1000.0);

        self.last_step = Some(now);
        self.step(gpu, seconds, camera);

        self.trails.flow.carried()
    }

    /// The two fields around the time on the GPU, and how far between them it is; a field already there is not sent
    /// again
    fn show(&mut self) {
        let Some(time) = self.time.or_else(|| self.times.first().copied()) else {
            return;
        };
        let (Some(before), after) = steps::around(&self.times, time) else {
            return;
        };

        if self.shown != Some((before, after)) {
            let was_next = self.shown.and_then(|(_, next)| next);

            if was_next == Some(before) {
                self.trails.flow.promote_next();
            } else {
                let f = &self.fields[before].field;

                self.trails
                    .set_field((f.width, f.height), (f.u.clone(), f.v.clone()), &f.bounds);
            }

            let next = after.map(|i| &self.fields[i].field);

            self.trails.flow.set_next(
                next.map(|f| f.u.clone()).unwrap_or_default(),
                next.map(|f| f.v.clone()).unwrap_or_default(),
            );
            self.shown = Some((before, after));
        }

        let blend = after.map_or(0.0, |i| {
            (time - self.times[before]) / (self.times[i] - self.times[before])
        });

        self.trails.flow.set_blend(blend);
    }
}

impl isard_map::map::layer::Layer for FlowLayer {
    // Its trails listed; its particles move when its application steps it (`advance`, `step`)
    fn update(&mut self, frame: &crate::Frame<'_>, _loading: &isard_map::map::update::FrameLoading<'_>) -> bool {
        self.trails.prepare(frame);

        false
    }

    /// Its list of the frame (`update`'s), its handles its own
    fn lists<'a>(&'a self, scene: &mut FrameScene<'a>, layering: Layering) {
        scene.layers.push(Listed {
            list: self.trails.list(),
            resources: &self.trails,
            layering,
        });
    }

    fn as_any_mut(&mut self) -> Option<&mut dyn std::any::Any> {
        Some(self)
    }

    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }
}

/// What a step of the particles needs of `camera` (its view now), particles born within `bounds`
#[must_use]
pub fn spawn(camera: &Camera, bounds: [f64; 4]) -> Spawn {
    let lat = crs::lon_lat(camera.center).y;
    let view = camera.view();
    let center_x = camera.center.x;

    Spawn {
        bounds,
        metres_per_pixel: camera.body.circumference() * lat.to_radians().cos() / camera.world_size(),
        area: camera.width * camera.height,
        radius: camera.body.radius,
        // On screen: in front of the camera, within the viewport (and a little past it), this side of the globe
        sees: Box::new(move |lon, lat| {
            let m = crs::mercator(lon, lat);
            let p = view.position(m, -(m.x - center_x).round());

            if view.globe.factor > 0.0 && !view.faces_camera(p) {
                return false;
            }

            let clip = view.view_proj * DVec4::new(p.x, p.y, p.z, 1.0);

            clip.w > 0.0 && (clip.x / clip.w).abs() <= 1.05 && (clip.y / clip.w).abs() <= 1.05
        }),
    }
}
