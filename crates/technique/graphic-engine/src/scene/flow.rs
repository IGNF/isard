//! The particles of the flow layers, carried by a field of velocities (the wind's east and north components on a grid
//! of longitudes and latitudes, metres a second): wind maps, currents. The field, the particles and their trails'
//! ring, which the renderer uploads (`Flow::step` hands it the rows of a slot, `renderer::flow` draws them). What it
//! needs of the map comes as values: the projection to Mercator, and each step's `Spawn` (the view's numbers and
//! whether a place is on screen), made by the layer from its camera.
//!
//! Each step (`step`, as many as the page asks, one per animation frame) moves the particles by the field at their
//! position (bilinear), at a speed on screen that does not depend on the zoom (`speed` pixels a second for 10 m/s), and
//! gives a new life to those too old, out of the field or out of the view, somewhere in the view: the screen keeps its
//! density at any zoom. Their last `slots` positions are a ring of slots in a table (`ROW` particles a row), drawn as
//! segments from the oldest to the newest, fading with their age, colored by the speed.

use glam::DVec2;

/// Longitude and latitude (degrees) to Mercator coordinates in [0, 1], y towards the south, latitudes past Web
/// Mercator's clamped: the map's projection (`isard_geodesy::crs::mercator`), given by the layer
pub type Mercator = fn(f64, f64) -> DVec2;

/// Particles a row of the table of the trails (the engines' tables' width)
pub const ROW: usize = 4096;

/// Most particles
pub const MAX_PARTICLES: usize = 1 << 18;
/// Most slots of a trail
pub const MAX_SLOTS: usize = 64;
/// Steps a particle lives, at least and at most (each one drawn between them)
const LIFE: (u32, u32) = (40, 160);
/// Longest step, seconds: a page held up (a hidden tab) does not throw the particles across the map
const MAX_STEP: f64 = 0.1;
/// Seconds of a step of the particles, a slot of their trails: the trails as long (in time) at any frame rate
const SLOT_SECONDS: f64 = 1.0 / 60.0;
/// Tries at a birth place in view where the field has a value before none, the particle then dead until the next step (on the globe,
/// half of them are past its horizon; in a city, a third in the buildings)
const BIRTH_TRIES: usize = 8;

/// A field of velocities on a grid of longitudes and latitudes: its points from west to east, rows from north to
/// south, the corner points' longitudes and latitudes given (the grid's points at the bounds, not cells)
#[derive(Default)]
struct Field {
    width: usize,
    height: usize,
    /// West, south, east, north (degrees)
    bounds: [f64; 4],
    /// East and north components (m/s), row after row; not a number where there is none
    u: Vec<f32>,
    v: Vec<f32>,
    /// Round the world: the column after the east one is the west one again
    wraps: bool,
    /// A second field on the same grid (the model's next hour, or the flow of a wind towards the north) and the
    /// weights of the two: the velocity is `weights[0]` times this field's plus `weights[1]` times the second's
    /// (between two hours, 1 - blend and blend)
    next: Option<(Vec<f32>, Vec<f32>)>,
    weights: [f64; 2],
}

impl Field {
    /// Its north-west and south-east corners in Mercator (`mercator` clamps the latitudes to Web Mercator's)
    fn mercator_bounds(&self, mercator: Mercator) -> (DVec2, DVec2) {
        let [west, south, east, north] = self.bounds;

        (mercator(west, north), mercator(east, south))
    }

    /// The field of `width` × `height` points over `bounds`, or None if the arrays do not hold them
    fn new(width: usize, height: usize, mut u: Vec<f32>, mut v: Vec<f32>, bounds: &[f64]) -> Option<Self> {
        let [west, south, east, north] = *bounds else {
            return None;
        };
        let n = width.checked_mul(height)?;

        if width < 2 || height < 2 || u.len() < n || v.len() < n || !(east > west && north > south) {
            return None;
        }

        u.truncate(n);
        v.truncate(n);

        Some(Self {
            width,
            height,
            bounds: [west, south, east, north],
            u,
            v,
            wraps: goes_round(width, [west, south, east, north]),
            next: None,
            weights: [1.0, 0.0],
        })
    }

    /// Whether another field lies on the same grid
    fn same_grid(&self, other: &Self) -> bool {
        self.width == other.width
            && self.height == other.height
            && self.bounds.iter().zip(other.bounds).all(|(a, b)| (a - b).abs() < 1e-9)
    }

    /// The velocity at a longitude and latitude (bilinear, m/s), None outside the field or where it has none
    fn at(&self, lon: f64, lat: f64) -> Option<(f64, f64)> {
        let around = Around::of((self.width, self.height), self.bounds, self.wraps, (lon, lat))?;
        let (mut u, mut v) = (around.mean(&self.u), around.mean(&self.v));

        // With the second field, as much of each as their weights say (the second not read at no weight)
        if let Some((u2, v2)) = self.next.as_ref() {
            let [a, b] = self.weights;

            (u, v) = (u * a, v * a);
            if b != 0.0 {
                u += around.mean(u2) * b;
                v += around.mean(v2) * b;
            }
        }

        (u.is_finite() && v.is_finite()).then_some((u, v))
    }
}

/// Whether a grid of `width` columns goes round the world: its last column one step short of a whole turn
#[must_use]
pub fn goes_round(width: usize, [west, _, east, _]: [f64; 4]) -> bool {
    let step = (east - west) / (width.max(2) - 1) as f64;

    (east - west + step - 360.0).abs() < step * 0.5
}

/// The four points of a grid around a place, each with its weight (bilinear)
pub struct Around([(usize, f64); 4]);

impl Around {
    /// Around a longitude and latitude, in a grid of `width` × `height` points (at least 2 × 2) from west to east and
    /// from north to south, its corner points at `bounds` (west, south, east, north), going round the world if `wraps`
    /// (`goes_round`); None outside it. A longitude is that of the copy of the world starting at its west: a grid may
    /// go past 180°
    #[must_use]
    pub fn of(
        (width, height): (usize, usize),
        [west, south, east, north]: [f64; 4],
        wraps: bool,
        (lon, lat): (f64, f64),
    ) -> Option<Self> {
        if width < 2 || height < 2 {
            return None;
        }

        let mut from_west = lon - west;

        if !(0.0..360.0).contains(&from_west) {
            from_west = from_west.rem_euclid(360.0);
        }

        let columns = (width - 1) as f64;
        let x = from_west / (east - west) * columns;
        let y = (north - lat) / (north - south) * (height - 1) as f64;

        if !(0.0..=columns + f64::from(u8::from(wraps))).contains(&x) || !(0.0..=(height - 1) as f64).contains(&y) {
            return None;
        }

        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (fx, fy) = (x - x0 as f64, y - y0 as f64);
        let column = |c: usize| if wraps { c % width } else { c.min(width - 1) };
        let (c0, c1) = (column(x0), column(x0 + 1));
        let (r0, r1) = (y0.min(height - 1) * width, (y0 + 1).min(height - 1) * width);

        Some(Self([
            (r0 + c0, (1.0 - fx) * (1.0 - fy)),
            (r0 + c1, fx * (1.0 - fy)),
            (r1 + c0, (1.0 - fx) * fy),
            (r1 + c1, fx * fy),
        ]))
    }

    /// The mean of a grid's `values` around the place; a point of no weight is not read (none there does not matter),
    /// not a number where another has none
    #[must_use]
    pub fn mean(&self, values: &[f32]) -> f64 {
        self.0
            .iter()
            .filter(|&&(_, weight)| weight > 0.0)
            .map(|&(point, weight)| values.get(point).map_or(f64::NAN, |&value| f64::from(value)) * weight)
            .sum()
    }
}

/// A particle: where it is (degrees), how many steps it has lived and will live
#[derive(Clone, Copy, Default)]
struct Particle {
    lon: f64,
    lat: f64,
    age: u32,
    life: u32,
}

/// The longitudes a view and a field that does not go round the world both have, on the field's copy of the world: the
/// view's may be another one across the antimeridian. Two ranges where the view meets the field on two copies, its two
/// ends in the view's; the second, or both, empty else
fn shared_longitudes((view_west, view_east): (f64, f64), (west, east): (f64, f64)) -> [(f64, f64); 2] {
    // A view round the world sees the field whole
    if view_east - view_west >= 360.0 {
        return [(west, east), (west, west)];
    }

    let nearest = (((west + east) - (view_west + view_east)) / 720.0).round() * 360.0;
    let mut met = [nearest - 360.0, nearest, nearest + 360.0]
        .into_iter()
        .map(|turn| (west.max(view_west + turn), east.min(view_east + turn)))
        .filter(|(from, to)| from < to);

    [(); 2].map(|()| met.next().unwrap_or((west, west)))
}

/// Where particles are born and live: one or two ranges of longitudes, between two latitudes (degrees)
#[derive(Clone, Copy)]
struct Area {
    longitudes: [(f64, f64); 2],
    south: f64,
    north: f64,
}

impl Area {
    const fn of(longitudes: [(f64, f64); 2], south: f64, north: f64) -> Self {
        Self {
            longitudes,
            south,
            north,
        }
    }

    fn is_empty(&self) -> bool {
        self.south >= self.north || self.longitudes.iter().all(|(west, east)| west >= east)
    }

    fn holds(&self, lon: f64, lat: f64) -> bool {
        lat >= self.south
            && lat <= self.north
            && self
                .longitudes
                .iter()
                .any(|(west, east)| west < east && (*west..=*east).contains(&lon))
    }

    /// The longitude at `share` (0 to 1) of the ranges, one after the other
    fn longitude(&self, share: f64) -> f64 {
        let [first, second] = self.longitudes;
        let along = share * ((first.1 - first.0) + (second.1 - second.0));

        if along <= first.1 - first.0 {
            first.0 + along
        } else {
            second.0 + along - (first.1 - first.0)
        }
    }
}

/// What a step needs of the view and the body, made by the layer from its camera each step
pub struct Spawn {
    /// Where particles are born: west, south, east, north (degrees), the view's on the ground
    pub bounds: [f64; 4],
    /// Metres a CSS pixel at the view's center
    pub metres_per_pixel: f64,
    /// The view's area (CSS pixels²)
    pub area: f64,
    /// The body's radius (metres)
    pub radius: f64,
    /// Whether a place (degrees) is on screen: in front of the camera, within the viewport, this side of the globe
    pub sees: Box<dyn Fn(f64, f64) -> bool>,
}

/// The look of the trails: the colors of the speeds (m/s, RGBA), width (CSS pixels), opacity, height over the ground
/// (metres), speed on screen (pixels a second for 10 m/s), particles moving for each 100 × 100 CSS pixels of the view
pub struct Style {
    /// Speeds (m/s), up to 8: the colors linear between them
    pub speeds: Vec<f32>,
    /// The colors of the speeds, RGBA 0-1 (four each)
    pub colors: Vec<f32>,
    /// CSS pixels
    pub width: f32,
    /// 0 to 1
    pub opacity: f32,
    /// Metres over the ground
    pub height: f32,
    /// Pixels a second for 10 m/s
    pub speed: f64,
    /// Particles moving for each 100 × 100 CSS pixels of the view
    pub density: f64,
}

/// The particles of a flow layer: its field, the particles, the ring of their positions (one slot a step: Mercator
/// offset from `origin`, speed, whether it goes on from the slot before) as the engines upload it
pub struct Flow {
    field: Field,
    particles: Vec<Particle>,
    /// Slots of the ring, the newest, how many are written
    slots: usize,
    head: usize,
    filled: usize,
    /// The particles moving in each slot of the ring: the trails drawn are those of the most
    moving: Vec<usize>,
    /// The particles of each slot of the ring whose rows may hold anything (past them, all still): a slot's upload
    /// goes as far as the more of these and the particles moving now, not the whole table (4 MB at the most)
    written: Vec<usize>,
    /// The particles (and their staging) that may be anything, the others all still and empty
    staged: usize,
    /// One slot, ready to upload: Mercator offset, speed, whether it goes on (four floats a particle)
    staging: Vec<f32>,
    origin: DVec2,
    /// The map's projection the positions are uploaded in
    mercator: Mercator,
    /// The look of the trails (`set_style`)
    pub style: Style,
    /// The random numbers of the births (xorshift), the same from one run to the next
    seed: u64,
    /// Seconds of the page's time not stepped yet (less than `SLOT_SECONDS`)
    pending: f64,
    /// The field carried particles in the last slot stepped, or will at the next (`advance`)
    carried: bool,
}

impl Flow {
    /// `particles` particles (rounded up to whole rows of the table) with trails of `slots` positions, uploaded in
    /// `mercator`'s coordinates
    #[must_use]
    pub fn new(particles: usize, slots: usize, mercator: Mercator) -> Self {
        let particles = particles.clamp(1, MAX_PARTICLES).div_ceil(ROW) * ROW;
        let slots = slots.clamp(2, MAX_SLOTS);

        Self {
            field: Field::default(),
            particles: vec![Particle::default(); particles],
            slots,
            head: 0,
            filled: 0,
            moving: vec![0; slots],
            written: vec![0; slots],
            staged: 0,
            staging: vec![0.0; particles * 4],
            origin: DVec2::splat(0.5),
            mercator,
            style: Style {
                speeds: vec![0.0, 25.0],
                colors: vec![0.6, 0.8, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0],
                width: 1.5,
                opacity: 0.9,
                height: 0.0,
                speed: 60.0,
                density: 60.0,
            },
            seed: 0x9e37_79b9_7f4a_7c15,
            pending: 0.0,
            carried: false,
        }
    }

    /// Particles in all (whole rows)
    #[must_use]
    pub fn particles(&self) -> usize {
        self.particles.len()
    }

    /// Rows of the table a slot takes
    #[must_use]
    pub fn rows(&self) -> usize {
        self.particles.len() / ROW
    }

    /// Slots of the ring, the newest, how many are written
    #[must_use]
    pub fn ring(&self) -> (usize, usize, usize) {
        (self.slots, self.head, self.filled)
    }

    /// The particles whose trails are drawn: those that moved in any slot of the ring (the others' slots are empty)
    #[must_use]
    pub fn drawn(&self) -> usize {
        self.moving.iter().copied().max().unwrap_or(0)
    }

    /// Whether the field carried particles in the last slot stepped, or will at the next: none (no field, none of its
    /// values in view, or no step yet), nothing moves until the view or the field changes, the map idles
    #[must_use]
    pub fn carried(&self) -> bool {
        self.carried
    }

    /// The Mercator origin of the positions uploaded
    #[must_use]
    pub fn origin(&self) -> DVec2 {
        self.origin
    }

    /// The field's north-west and south-east corners in Mercator (the extent the relief is read over)
    #[must_use]
    pub fn extent(&self) -> (DVec2, DVec2) {
        self.field.mercator_bounds(self.mercator)
    }

    /// A new field (`width` × `height` points over `bounds`, west, south, east, north); on the grid of the field
    /// before, the particles go on (its next field and blend kept), else they start again: whether they did
    pub fn set_field(&mut self, width: usize, height: usize, u: Vec<f32>, v: Vec<f32>, bounds: &[f64]) -> bool {
        let field = Field::new(width, height, u, v, bounds).unwrap_or_default();

        // On the same grid (the model's next hour), the particles go on; on another one they start again
        if field.width > 0 && field.same_grid(&self.field) {
            self.field = Field {
                next: self.field.next.take(),
                weights: self.field.weights,
                ..field
            };

            return false;
        }
        self.field = field;
        self.particles.fill(Particle::default());
        self.filled = 0;
        self.moving.fill(0);

        let (a, b) = self.field.mercator_bounds(self.mercator);

        self.origin = if self.field.wraps || self.field.width == 0 {
            DVec2::splat(0.5)
        } else {
            (a + b) / 2.0
        };

        true
    }

    /// The second field, on the layer's grid (east and north components; empty or of another size: none)
    pub fn set_next(&mut self, mut u: Vec<f32>, mut v: Vec<f32>) {
        let n = self.field.width * self.field.height;

        self.field.next = (n > 0 && u.len() >= n && v.len() >= n).then(|| {
            u.truncate(n);
            v.truncate(n);

            (u, v)
        });
    }

    /// The second field becomes the field (the model's next hour reached), none after it; the particles go on
    pub fn promote_next(&mut self) {
        if let Some((u, v)) = self.field.next.take() {
            self.field.u = u;
            self.field.v = v;
        }
        self.field.weights = [1.0, 0.0];
    }

    /// How far towards the second field, 0 to 1 (between two of the model's hours)
    pub fn set_blend(&mut self, blend: f64) {
        let blend = if blend.is_finite() { blend.clamp(0.0, 1.0) } else { 0.0 };

        self.field.weights = [1.0 - blend, blend];
    }

    /// The weights of the field and the second one, any numbers (a wind of `a` towards the east and `b` towards the
    /// north from the flows of a wind of 1 m/s each way)
    pub fn set_weights(&mut self, a: f64, b: f64) {
        self.field.weights = [a, b].map(|w| if w.is_finite() { w } else { 0.0 });
    }

    /// The look of the trails: speeds (m/s) and their colors (RGBA 0-1, four each), up to 8; width (CSS pixels),
    /// opacity, height over the ground (metres), speed on screen (pixels a second for 10 m/s), particles moving for
    /// each 100 × 100 CSS pixels of the view
    pub fn set_style(&mut self, speeds: &[f32], colors: &[f32], look: [f32; 3], speed: f64, density: f64) {
        let [width, opacity, height] = look;
        let n = speeds.len().min(colors.len() / 4).min(8);

        if n > 0 {
            self.style.speeds = speeds[..n].to_vec();
            self.style.colors = colors[..n * 4].to_vec();
        }
        self.style.width = width.max(0.0);
        self.style.opacity = opacity.clamp(0.0, 1.0);
        self.style.height = height;
        self.style.speed = speed.max(0.0);
        self.style.density = density.max(0.0);
    }

    /// A random number in [0, 1)
    fn random(&mut self) -> f64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;

        (self.seed >> 11) as f64 / (1u64 << 53) as f64
    }

    /// A new life somewhere on screen in `area` where the field has a value (in a street, not in a building), a
    /// while to live
    fn born(&mut self, area: &Area, spawn: &Spawn) -> Particle {
        // Even over the sphere: by the sine of the latitude
        let (s0, s1) = (area.south.to_radians().sin(), area.north.to_radians().sin());
        let mut at = None;

        for _ in 0..BIRTH_TRIES {
            let lon = area.longitude(self.random());
            let place = (lon, (s0 + self.random() * (s1 - s0)).asin().to_degrees());

            if (spawn.sees)(place.0, place.1) && self.field.at(place.0, place.1).is_some() {
                at = Some(place);

                break;
            }
        }

        let life = LIFE.0 + (self.random() * f64::from(LIFE.1 - LIFE.0)) as u32;

        // No place found: born dead, to try again the next step (kept off screen, it lived its whole life there)
        at.map_or_else(Particle::default, |(lon, lat)| Particle {
            lon: if self.field.wraps {
                (lon + 180.0).rem_euclid(360.0) - 180.0
            } else {
                lon
            },
            lat,
            age: 0,
            life,
        })
    }

    /// Moves the particles by `seconds` of the page's time: a step and a slot of their trails for each `SLOT_SECONDS`
    /// gone by (the rest kept for the next time), each slot handed to `upload` (its first row in the table, its rows'
    /// floats); whether they moved (none with no field or none in view: nothing to draw again)
    pub fn step(&mut self, seconds: f64, spawn: &Spawn, mut upload: impl FnMut(usize, &[f32])) -> bool {
        let mut moved = false;

        // Not a number (a page's first frame with no time before): no time gone by, else `pending` would stay NaN
        if seconds.is_finite() {
            self.pending += seconds.clamp(0.0, MAX_STEP);
        }
        while self.pending >= SLOT_SECONDS - 1e-9 {
            self.pending -= SLOT_SECONDS;
            self.carried = self.advance(spawn, &mut upload);
            moved |= self.carried;
        }

        moved
    }

    /// One step of the particles (`SLOT_SECONDS`), their new slot uploaded; whether the field carried any or one was
    /// born where it carries it at the next step
    fn advance(&mut self, spawn: &Spawn, upload: &mut impl FnMut(usize, &[f32])) -> bool {
        if self.field.width == 0 {
            return false;
        }

        let dt = SLOT_SECONDS;
        let [fw, fs, fe, fn_] = self.field.bounds;
        let [vw, vs, ve, vn] = spawn.bounds;
        // Born in the view, within the field (anywhere around the world for a field round it)
        let area = if self.field.wraps {
            Area::of([(vw, ve), (vw, vw)], vs.max(fs), vn.min(fn_))
        } else {
            Area::of(shared_longitudes((vw, ve), (fw, fe)), vs.max(fs), vn.min(fn_))
        };

        if area.is_empty() {
            return false;
        }

        // Metres moved a second for each m/s: `speed` pixels a second at 10 m/s, whatever the zoom
        let scale = spawn.metres_per_pixel * self.style.speed / 10.0 * dt;
        let radius = spawn.radius;
        // Its longitude on the view's copy of the world (past ±180° across the antimeridian) for a field round it
        let wraps = self.field.wraps;
        let inside = move |p: &Particle| {
            let lon = if wraps {
                vw + (p.lon - vw).rem_euclid(360.0)
            } else {
                p.lon
            };

            area.holds(lon, p.lat)
        };

        // As many moving as the view's area takes (the screen as dense at any zoom), the others still and not drawn
        let active = ((spawn.area / 10_000.0 * self.style.density).ceil() as usize).min(self.particles.len());

        // Those still now that moved before: still and empty (those past them already are)
        if self.staged > active {
            self.staging[active * 4..self.staged * 4]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .for_each(|t| t[3] = 0.0);
            self.particles[active..self.staged].fill(Particle::default());
        }
        self.staged = active;

        // Those carried by the field this step, and whether one was born where the field has a value (it moves at the
        // next step): neither, a field with no value in view, nothing to draw again
        let mut carried = 0;
        let mut born_carried = false;

        for i in 0..active {
            let mut p = self.particles[i];
            let moved = (p.life > 0 && p.age < p.life && inside(&p))
                .then(|| self.field.at(p.lon, p.lat))
                .flatten();
            let (goes_on, speed) = if let Some((u, v)) = moved {
                let lat = p.lat.to_radians();

                p.lon += (u * scale / (radius * lat.cos().max(1e-3))).to_degrees();
                p.lat = (p.lat + (v * scale / radius).to_degrees()).clamp(-85.0, 85.0);
                if self.field.wraps {
                    p.lon = (p.lon + 180.0).rem_euclid(360.0) - 180.0;
                }
                p.age += 1;
                carried += 1;

                (true, u.hypot(v))
            } else {
                p = self.born(&area, spawn);
                // Dead when no place was found: carried by nothing, wherever it is
                born_carried = born_carried || (p.life > 0 && self.field.at(p.lon, p.lat).is_some());

                (false, 0.0)
            };
            let m = (self.mercator)(p.lon, p.lat) - self.origin;
            // Across the antimeridian: no segment between the two copies of the world
            let jumps = (f64::from(self.staging[i * 4]) - m.x).abs() > 0.25;

            self.particles[i] = p;
            self.staging[i * 4..i * 4 + 4].copy_from_slice(&[
                m.x as f32,
                m.y as f32,
                speed as f32,
                f32::from(u8::from(goes_on && !jumps && self.filled > 0)),
            ]);
        }

        self.head = (self.head + 1) % self.slots;
        self.filled = (self.filled + 1).min(self.slots);
        self.moving[self.head] = active;

        // The rows of the particles moving now and of those this slot held before (still now: their rows made empty)
        let rows = self.rows();
        let upload_rows = active.max(self.written[self.head]).div_ceil(ROW);

        self.written[self.head] = active;
        if upload_rows > 0 {
            upload(self.head * rows, &self.staging[..upload_rows * ROW * 4]);
        }

        carried > 0 || born_carried
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    #[test]
    fn the_field_is_read_between_its_points_and_round_the_world() {
        // 4 × 3 points round the world (0°, 90°, 180°, 270°), from 60° N to 60° S: u = the column, v = the row
        let u: Vec<f32> = (0..12).map(|i| (i % 4) as f32).collect();
        let v: Vec<f32> = (0..12).map(|i| (i / 4) as f32).collect();
        let field = Field::new(4, 3, u, v, &[0.0, -60.0, 270.0, 60.0]).unwrap();

        assert!(field.wraps);
        assert_eq!(field.at(45.0, 60.0), Some((0.5, 0.0)));
        assert_eq!(field.at(0.0, 0.0), Some((0.0, 1.0)));
        // Past the last column: towards the first again, and west of 0° the same as east of 270°
        assert_eq!(field.at(315.0, 60.0), Some((1.5, 0.0)));
        assert_eq!(field.at(-45.0, 60.0), field.at(315.0, 60.0));
        // Outside its latitudes: none
        assert_eq!(field.at(0.0, 70.0), None);

        // A field of a region: none outside, not a number is none
        let mut region = Field::new(
            2,
            2,
            vec![1.0, 1.0, 1.0, f32::NAN],
            vec![0.0; 4],
            &[2.0, 48.0, 3.0, 49.0],
        )
        .unwrap();

        assert!(!region.wraps);
        assert_eq!(region.at(2.0, 49.0), Some((1.0, 0.0)));
        assert_eq!(region.at(1.9, 48.5), None);
        assert_eq!(region.at(2.9, 48.1), None);
        region.u[3] = 1.0;
        assert_eq!(region.at(2.9, 48.1), Some((1.0, 0.0)));
        // Halfway to a next field
        region.next = Some((vec![3.0; 4], vec![2.0; 4]));
        region.weights = [0.5, 0.5];
        assert_eq!(region.at(2.0, 49.0), Some((2.0, 1.0)));
        // Any weights: 2 times the first plus 3 times the second (a wind from the flows of two of 1 m/s)
        region.weights = [2.0, 3.0];
        assert_eq!(region.at(2.0, 49.0), Some((11.0, 6.0)));
        // Arrays too short or bounds upside down: no field
        assert!(Field::new(3, 3, vec![0.0; 8], vec![0.0; 9], &[0.0, 0.0, 1.0, 1.0]).is_none());
        assert!(Field::new(2, 2, vec![0.0; 4], vec![0.0; 4], &[1.0, 0.0, 0.0, 1.0]).is_none());
    }

    #[test]
    fn a_field_met_on_two_copies_of_the_world_has_particles_on_both() {
        // From 100° E to 100° W, seen from 150° W to 150° E: its west in the view as it is, its east a turn away
        let mut flow = Flow::new(256, 4, |lon, lat| DVec2::new(lon / 360.0 + 0.5, 0.5 - lat / 180.0));

        flow.field = Field::new(17, 2, vec![5.0; 34], vec![0.0; 34], &[100.0, -20.0, 260.0, -10.0]).unwrap();

        let (west, east) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        let born = (west.clone(), east.clone());
        let spawn = Spawn {
            bounds: [-150.0, -20.0, 150.0, -10.0],
            metres_per_pixel: 1000.0,
            area: 1e6,
            radius: 6_378_137.0,
            sees: Box::new(move |lon, _| {
                let side = if (100.0..150.0).contains(&lon) {
                    &born.0
                } else {
                    &born.1
                };

                side.set(side.get() + 1);

                true
            }),
        };

        flow.step(SLOT_SECONDS, &spawn, |_, _| ());
        assert!(west.get() > 0 && east.get() > 0, "{west:?} {east:?}");
    }

    #[test]
    fn births_stay_in_the_view_whatever_the_field_s_width() {
        let world = (-180.0, 180.0);

        // A field with both ends of the world, seen from close, then across the antimeridian
        assert_eq!(
            super::shared_longitudes((2.0, 2.5), world),
            [(2.0, 2.5), (-180.0, -180.0)]
        );
        assert_eq!(
            super::shared_longitudes((179.0, 182.0), world),
            [(-180.0, -178.0), (179.0, 180.0)]
        );
        // Nothing in common
        assert_eq!(
            super::shared_longitudes((0.0, 20.0), (170.0, 190.0)),
            [(170.0, 170.0); 2]
        );

        let area = super::Area::of([(-180.0, -178.0), (179.0, 180.0)], 0.0, 1.0);

        for share in [0.0, 0.2, 0.33, 0.34, 0.9, 1.0] {
            assert!(area.holds(area.longitude(share), 0.5), "{share}");
        }
        assert!(!area.holds(0.0, 0.5));
    }

    /// The births tried in one step of `field` seen over `bounds`, and whether the step asks for another frame; `sees`
    /// answers whether a place is in view
    fn births(field: Field, bounds: [f64; 4], sees: fn(f64, f64) -> bool) -> (Vec<(f64, f64)>, bool) {
        let mut flow = Flow::new(256, 4, |lon, lat| DVec2::new(lon / 360.0 + 0.5, 0.5 - lat / 180.0));
        let tried = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let told = tried.clone();

        flow.field = field;

        let spawn = Spawn {
            bounds,
            metres_per_pixel: 1000.0,
            area: 1e6,
            radius: 6_378_137.0,
            sees: Box::new(move |lon, lat| {
                told.borrow_mut().push((lon, lat));
                sees(lon, lat)
            }),
        };
        let goes_on = flow.step(SLOT_SECONDS, &spawn, |_, _| ());

        (tried.take(), goes_on)
    }

    #[test]
    fn a_field_given_at_both_ends_of_the_world_is_born_in_the_view_alone() {
        // 361 columns, 180° W and 180° E both given
        let field = Field::new(361, 2, vec![5.0; 722], vec![0.0; 722], &[-180.0, -80.0, 180.0, 80.0]).unwrap();
        let (tried, goes_on) = births(field, [2.0, 48.0, 2.5, 48.5], |_, _| true);

        assert!(goes_on && !tried.is_empty());
        assert!(
            tried
                .iter()
                .all(|(lon, lat)| (2.0..=2.5).contains(lon) && (48.0..=48.5).contains(lat))
        );
    }

    #[test]
    fn a_map_that_sees_no_place_of_a_field_is_left_at_rest() {
        // The field has a value at 0° N 0° E, where a particle not born stands
        let field = Field::new(2, 2, vec![5.0; 4], vec![0.0; 4], &[-10.0, -10.0, 10.0, 10.0]).unwrap();
        let (tried, goes_on) = births(field, [-5.0, -5.0, 5.0, 5.0], |_, _| false);

        assert!(!tried.is_empty() && !goes_on);
    }

    #[test]
    fn a_field_across_the_antimeridian_has_particles_seen_from_either_side() {
        // From 170° E to 170° W, seen from 175° W: the camera's copy of the world goes from -185 to -165
        let bounds_seen = |bounds: [f64; 4]| {
            let mut flow = Flow::new(256, 4, |lon, lat| DVec2::new(lon / 360.0 + 0.5, 0.5 - lat / 180.0));

            flow.field = Field::new(2, 2, vec![5.0; 4], vec![0.0; 4], &[170.0, -20.0, 190.0, -10.0]).unwrap();

            let spawn = Spawn {
                bounds,
                metres_per_pixel: 1000.0,
                area: 1e6,
                radius: 6_378_137.0,
                sees: Box::new(|_, _| true),
            };

            flow.step(SLOT_SECONDS, &spawn, |_, _| ())
        };

        assert!(bounds_seen([175.0, -20.0, 185.0, -10.0]));
        assert!(bounds_seen([-185.0, -20.0, -165.0, -10.0]));
        assert!(bounds_seen([-190.0, -20.0, 190.0, -10.0]), "both ends of the world");
        assert!(!bounds_seen([0.0, -20.0, 20.0, -10.0]), "elsewhere");
    }
}
