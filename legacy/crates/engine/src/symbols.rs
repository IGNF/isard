//! The map's labels without a GPU: their glyphs and icons added to the map's atlases (packed by the renderer,
//! `isard_graphic_engine::renderer::glyph_atlas`), a symbol layer's labels and style from flat arrays, and their placement (the top layer first,
//! a label shown only where none placed before it is). Any backend's engine calls it on its map

use crate::host::Error;
use crate::layer::LayerState;
use crate::map::LayerSlots;
use crate::map::{Map, Slot};
use glam::DVec2;
use isard_data::style::layer::stops_of;
use isard_graphic_engine::renderer::collisions;
use isard_graphic_engine::renderer::frame::Relief as ReliefPages;
use isard_layers::labels::placement::{Relief, Scene};
use isard_layers::relief::kept::KeptAltitudes;
use isard_map::camera::{Camera, View};
use isard_rhi::memory::Gpu;
use isard_scene::cartography::symbols::SymbolLayer;

/// Runs `place` on the placement's scene of `camera` and `view` over `relief` (its tiles and exaggeration, if any)
pub fn with_scene<T>(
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

impl<L: LayerState + ?Sized, C> Map<L, C> {
    /// Glyph bitmaps for the labels, packed into the map's glyph atlas (written to the GPU's memory by the next frame,
    /// `Atlases::upload`): `glyphs` gives
    /// for each its font's number in `fonts`, its code point, its bitmap's width and height (its buffer included),
    /// `bitmaps` them one after the other. A glyph of a font and code point added before keeps its place. The place of
    /// each (x, y of its texels' top left corner, `y` counting the rows of the pages before its own), -1, -1 for a
    /// glyph without ink or past the atlas's last page
    pub fn add_glyphs(&mut self, fonts: &[String], glyphs: &[u32], bitmaps: &[u8]) -> Vec<i32> {
        let mut places = Vec::with_capacity(glyphs.len() / 2);
        let mut offset = 0;

        let (glyphs, _) = glyphs.as_chunks::<4>();

        for &[font, code, width, height] in glyphs {
            let end = (offset + (width * height) as usize).min(bitmaps.len());
            let font = fonts.get(font as usize).map_or("", String::as_str);
            let place = self
                .atlases
                .glyphs
                .add(font, code, (width, height), &bitmaps[offset..end]);
            let (x, y) = place.map_or((-1, -1), |(x, y)| (x as i32, y as i32));

            places.extend([x, y]);
            offset = end;
        }

        places
    }

    /// An icon of `size` RGBA pixels (not premultiplied), packed into the map's icon atlas (written to the GPU's memory
    /// by the next frame); its place (its texels' top left corner), none for an empty one or once the atlas is full
    pub fn add_icon(&mut self, size: (u32, u32), rgba: &[u8]) -> Option<(u32, u32)> {
        self.atlases.icons.add(size, rgba)
    }

    /// The labels of symbol layer `id` (`SymbolLayer::set_labels`: their anchors, boxes and styles, their glyphs'
    /// quads, the paths of those along lines), written into `gpu`'s memory
    ///
    /// # Errors
    ///
    /// A buffer past the GPU's limits
    pub fn set_symbols(
        &mut self,
        gpu: &dyn Gpu,
        id: u32,
        (anchors, boxes, styles): (&[f64], &[f32], &[f32]),
        (quads, paths): (&[f32], &[f64]),
    ) -> Result<(), Error> {
        if let Some(layer) = self.layers.scene_layer_mut::<SymbolLayer>(id) {
            layer.set_labels(gpu, (anchors, boxes, styles), quads, paths)?;
        }

        Ok(())
    }

    /// The style of symbol layer `id`: its labels' size and opacity as zoom stops (left as they are where none is
    /// given), its zoom range, whether it shows, whether what stands hides its labels
    pub fn set_symbol_layer(
        &mut self,
        id: u32,
        (size, opacity): (&[f32], &[f32]),
        (min_zoom, max_zoom): (f64, f64),
        (visible, occluded): (bool, bool),
    ) {
        if let Some(layer) = self.layers.scene_layer_mut::<SymbolLayer>(id) {
            let style = &mut layer.labels.style;

            if let Some(size) = stops_of(size) {
                style.size = size;
            }
            if let Some(opacity) = stops_of(opacity) {
                style.opacity = opacity;
            }
            style.min_zoom = min_zoom;
            style.max_zoom = max_zoom;
            style.visible = visible;
            style.occluded = occluded;
        }
    }

    /// Longitudes and latitudes the view covers on the ground, `[west, south, east, north]` (degrees, within the
    /// world's): the screen's border cast on the ground, or on the far plane where it passes the horizon
    #[must_use]
    pub fn bounds(&self) -> [f64; 4] {
        let [west, south, east, north] = self.nav.camera.view_bounds();

        [west.max(-180.0), south, east.min(180.0), north]
    }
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
/// grid, the symbol layers it places (by id, from the top), how many of them are whole
struct Stepping {
    camera: Camera,
    view: View,
    grid: collisions::BoxGrid,
    layers: Vec<u32>,
    whole: usize,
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
    /// Places the labels of `layers`' symbol layers for `camera` and its `view`, over `relief`, at `now` (ms) the
    /// camera `moving` or not, as `placing` says. Whether a frame is wanted (a layer waits for what it places, a
    /// placement goes on over the next frames)
    pub fn place<L: LayerState + ?Sized, C>(
        &mut self,
        layers: &mut crate::map::Layers<L, C>,
        (camera, view): (&Camera, &View),
        relief: Option<ReliefPages<KeptAltitudes>>,
        (now, moving): (f64, bool),
        placing: Placing,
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
            self.step(layers, (camera, view), relief, now);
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
            for symbols in symbol_layers(layers) {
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
    fn step<L: LayerState + ?Sized, C>(
        &mut self,
        layers: &mut crate::map::Layers<L, C>,
        (camera, view): (&Camera, &View),
        relief: Option<ReliefPages<KeptAltitudes>>,
        now: f64,
    ) {
        let ids: Vec<u32> = layers
            .iter_mut()
            .rev()
            .filter_map(|(id, slot)| is_symbols(slot).then_some(id))
            .collect();
        let mut stepping = match self.stepping.take() {
            Some(stepping) if stepping.layers == ids => stepping,
            _ => {
                for (_, slot) in layers.iter_mut() {
                    if let Slot::Layer(layer) = slot {
                        layer.forget_placement();
                    }
                }
                self.placed_at = now;

                Stepping {
                    camera: camera.clone(),
                    view: view.clone(),
                    grid: collisions::BoxGrid::new(camera.width, camera.height),
                    layers: ids,
                    whole: 0,
                }
            }
        };
        let deadline = crate::host::now() + isard_graphic_engine::renderer::frame::PLACE_STEP_MS;
        let mut stop = || crate::host::now() > deadline;
        let mut whole = true;
        let Stepping {
            camera: at,
            view: at_view,
            grid,
            whole: done,
            ..
        } = &mut stepping;

        with_scene((at, at_view), relief, |scene| {
            for symbols in symbol_layers(layers).skip(*done) {
                if !symbols.labels.place_step(scene, grid, &mut stop) {
                    whole = false;
                    break;
                }
                *done += 1;
            }
        });
        if whole {
            for (_, slot) in layers.iter_mut() {
                if let Slot::Layer(layer) = slot {
                    layer.commit_placement();
                }
            }
        } else {
            self.stepping = Some(stepping);
        }
    }
}

/// Whether a slot holds a symbol layer
fn is_symbols<L: LayerState + ?Sized, C>(slot: &mut Slot<L, C>) -> bool {
    match slot {
        Slot::Layer(layer) => layer.scene_mut().is_some_and(|scene| scene.is::<SymbolLayer>()),
        Slot::Raster(_) => false,
    }
}

/// The symbol layers of `layers`, from the top down
fn symbol_layers<L: LayerState + ?Sized, C>(
    layers: &mut crate::map::Layers<L, C>,
) -> impl Iterator<Item = &mut SymbolLayer> {
    layers.iter_mut().rev().filter_map(|(_, slot)| match slot {
        Slot::Layer(layer) => layer.scene_mut().and_then(|scene| scene.downcast_mut::<SymbolLayer>()),
        Slot::Raster(_) => None,
    })
}
