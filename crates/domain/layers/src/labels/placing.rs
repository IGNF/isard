//! The symbol layers of a map placed together in each frame (`layer`), the top layer first, a label shown only where
//! none placed before it is: over several frames while the camera moves, in full once it stops

use crate::labels::layer::SymbolLayer;
use crate::labels::placement::{Relief, Scene};
use glam::DVec2;
use isard_graphic_engine::renderer::collisions;
use isard_graphic_engine::renderer::frame::Relief as ReliefPages;
use isard_map::camera::{Camera, View};
use isard_map::ground::kept::KeptAltitudes;
use isard_map::map::layer::Layer as _;

/// Runs `place` on the placement's scene of `camera` and `view` over `relief` (its tiles and exaggeration, if any)
fn with_scene<T>(
    (camera, view): (&Camera, &View),
    relief: Option<ReliefPages<KeptAltitudes>>,
    place: impl FnOnce(&Scene) -> T,
) -> T {
    let altitude = |m: DVec2| relief.and_then(|relief| relief.altitudes.altitude(m));
    let copies = view.copies();

    place(&Scene {
        camera,
        view,
        copies: &copies,
        relief: relief.map(|relief| Relief {
            altitude: &altitude,
            generation: relief.pages.pool.generation(),
            exaggeration: relief.exaggeration,
        }),
    })
}

/// How a view's labels are placed in a frame (`Placement::place`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placing {
    /// The camera's view: in full each frame the camera is still, over several frames while it moves (`PLACE_STEP_MS`
    /// a frame), the labels shown following the camera meanwhile
    Camera,
    /// An immersive session's first eye: in full every `FADE_MS` at most, the head never quite still (its frames drawn
    /// whether it moves or not), the labels shown following it in between
    Eye,
    /// An immersive session's second eye: as placed for the first, both eyes showing the same labels (two placements
    /// would fade them back and forth)
    Kept,
}

/// The labels' placement of a map, the same on every host: from the top layer down, a label shows only where none
/// placed before it does. While the camera moves, a placement is worked out anew over several frames
/// (`PLACE_STEP_MS` of each, a city's thousands of candidates taking 3 to 14 ms at once), the last one following the
/// camera meanwhile; at once when it stops, at most every `FADE_MS` otherwise
pub struct Placement {
    /// The grid of the labels shown, kept from frame to frame
    grid: Option<collisions::BoxGrid>,
    /// When the last placement in full began (ms)
    placed_at: f64,
    /// The placement under way over several frames, if any
    stepping: Option<Stepping>,
}

/// A placement of the labels worked out over several frames: for the camera and view of the frame it started in, its
/// grid, the symbol layers it places (by id, from the top), how many of them are placed
struct Stepping {
    camera: Camera,
    view: View,
    grid: collisions::BoxGrid,
    layers: Vec<u32>,
    layers_placed: usize,
}

impl Default for Placement {
    fn default() -> Self {
        Self {
            grid: None,
            placed_at: f64::NEG_INFINITY,
            stepping: None,
        }
    }
}

impl Placement {
    /// Places the labels of `layers` (a map's symbol layers with their ids, from the top down) for `camera` and its
    /// `view`, over `relief`, at `now` (ms) the camera `moving` or not, as `placing` says; `clock` (ms) bounds the part
    /// of a frame it takes. Returns whether another frame is wanted: a layer waits for what it places, or a placement
    /// goes on over the next frames
    pub fn place(
        &mut self,
        layers: &mut [(u32, &mut SymbolLayer)],
        (camera, view): (&Camera, &View),
        relief: Option<ReliefPages<KeptAltitudes>>,
        (now, moving): (f64, bool),
        placing: Placing,
        clock: &dyn Fn() -> f64,
    ) -> bool {
        let due = now - self.placed_at >= isard_graphic_engine::renderer::frame::FADE_MS;
        let full = match placing {
            Placing::Camera => !moving || due,
            Placing::Eye => due,
            Placing::Kept => return false,
        };
        let stepped = moving && placing == Placing::Camera;
        let mut wanted = false;

        if stepped && (full || self.stepping.is_some()) {
            self.step(layers, (camera, view), relief, (now, clock));
            wanted = true;
        }
        if !stepped {
            self.stepping = None;
        }

        let full = full && !stepped;
        let mut grid = self
            .grid
            .take()
            .unwrap_or_else(|| collisions::BoxGrid::new(camera.width, camera.height));

        grid.reset(camera.width, camera.height);
        with_scene((camera, view), relief, |scene| {
            for (_, symbols) in &mut *layers {
                wanted |= symbols.labels.place(scene, &mut grid, full);
            }
        });
        if full {
            self.placed_at = now;
        }
        self.grid = Some(grid);

        wanted
    }

    /// Goes on with the placement worked out over several frames, `PLACE_STEP_MS` of it, from the top layer down:
    /// started for this frame's camera if none is under way (or the symbol layers changed), shown once every layer's
    /// is whole
    fn step(
        &mut self,
        layers: &mut [(u32, &mut SymbolLayer)],
        (camera, view): (&Camera, &View),
        relief: Option<ReliefPages<KeptAltitudes>>,
        (now, clock): (f64, &dyn Fn() -> f64),
    ) {
        let ids: Vec<u32> = layers.iter().map(|(id, _)| *id).collect();
        let mut stepping = match self.stepping.take() {
            Some(stepping) if stepping.layers == ids => stepping,
            _ => {
                for (_, symbols) in &mut *layers {
                    symbols.forget_placement();
                }
                self.placed_at = now;

                Stepping {
                    camera: camera.clone(),
                    view: view.clone(),
                    grid: collisions::BoxGrid::new(camera.width, camera.height),
                    layers: ids,
                    layers_placed: 0,
                }
            }
        };
        let deadline = clock() + isard_graphic_engine::renderer::frame::PLACE_STEP_MS;
        let mut stop = || clock() > deadline;
        let mut finished = true;
        let Stepping {
            camera: at,
            view: at_view,
            grid,
            layers_placed,
            ..
        } = &mut stepping;

        with_scene((at, at_view), relief, |scene| {
            for (_, symbols) in layers.iter_mut().skip(*layers_placed) {
                if !symbols.labels.place_step(scene, grid, &mut stop) {
                    finished = false;
                    break;
                }
                *layers_placed += 1;
            }
        });
        if finished {
            for (_, symbols) in &mut *layers {
                symbols.commit_placement();
            }
        } else {
            self.stepping = Some(stepping);
        }
    }
}
