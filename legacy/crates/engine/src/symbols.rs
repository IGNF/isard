//! The map's labels without a GPU: the glyph and icon atlases its symbol layers read (images of the GPU's memory, written
//! a region at a time), a symbol layer's labels and style from flat arrays, and their placement (the top layer first,
//! a label shown only where none placed before it is). Any backend's engine calls it on its map

use crate::host::Error;
use crate::layer::LayerState;
use crate::map::{Map, Slot};
use glam::DVec2;
use isard_core::cartography::symbols::{Relief, Scene, collision};
use isard_core::draw::gpu::{ArrayFormat, Gpu, Image, Object};
use isard_core::draw::overlay::TilePool;
use isard_core::style::stops_of;
use isard_core::view::camera::{Camera, View};
use isard_scene::cartography::symbols::SymbolLayer;

/// Pages of the glyph atlas at most
pub const MAX_PAGES: u32 = 256;

/// The glyph atlas of a map: signed distances, one byte per texel, in pages of one size (an array of the GPU's memory)
pub struct GlyphAtlas {
    image: Image,
    /// Size of a page
    size: (u32, u32),
    /// Pages in use
    pages: u32,
}

impl GlyphAtlas {
    /// What a described group binds, and the size of a page (pixels)
    #[must_use]
    pub fn bound(&self) -> (Object, (u32, u32)) {
        (self.image.object(), self.size)
    }
}

/// The icon atlas of a map: RGBA, premultiplied (distance field icons: the distance in alpha), an image of the GPU's
/// memory
pub struct IconAtlas {
    image: Image,
    /// Its size, pixels
    size: (u32, u32),
}

impl IconAtlas {
    /// What a described group binds, and its size (pixels)
    #[must_use]
    pub fn bound(&self) -> (Object, (u32, u32)) {
        (self.image.object(), self.size)
    }
}

/// The size of an atlas of `width` × `height`, if each is positive and within the GPU's largest texture (`most`)
fn atlas_size(width: i32, height: i32, most: u32) -> Option<(u32, u32)> {
    let side = |length: i32| {
        u32::try_from(length)
            .ok()
            .filter(|&length| length > 0 && length <= most)
    };

    Some((side(width)?, side(height)?))
}

/// Whether a region of `width` × `height` at (`x`, `y`) lies in an image of `size`
fn region_fits(x: i32, y: i32, width: i32, height: i32, size: (u32, u32)) -> bool {
    let inside =
        |at: i32, length: i32, size: u32| at >= 0 && length > 0 && i64::from(at) + i64::from(length) <= i64::from(size);

    inside(x, width, size.0) && inside(y, height, size.1)
}

/// Bytes of a region of `width` × `height` texels of `texel` bytes, if positive and not overflowing
fn region_bytes(width: i32, height: i32, texel: usize) -> Option<usize> {
    usize::try_from(width)
        .ok()?
        .checked_mul(usize::try_from(height).ok()?)?
        .checked_mul(texel)
}

/// Runs `place` on the placement's scene of `camera` and `view` over `relief` (its tiles and exaggeration, if any)
pub fn with_scene<T>(
    (camera, view): (&Camera, &View),
    relief: Option<(&dyn TilePool, f32)>,
    place: impl FnOnce(&Scene) -> T,
) -> T {
    let altitude = |m: DVec2| relief.and_then(|(source, _)| source.altitude(m));
    let copies = view.copies();

    place(&Scene {
        camera,
        view,
        copies: &copies,
        relief: relief.map(|(source, exaggeration)| Relief {
            altitude: &altitude,
            generation: source.generation(),
            exaggeration,
        }),
    })
}

impl<L: LayerState + ?Sized, C> Map<L, C> {
    /// The glyph atlas shared by the symbol layers: `pages` pages of `width` × `height` bytes, made again empty in
    /// `gpu`'s memory, `most` the GPU's largest texture
    ///
    /// # Errors
    ///
    /// A size not positive or past the GPU's largest texture, pages not 1 to `MAX_PAGES`, or no array of that size
    pub fn set_glyph_pages(
        &mut self,
        gpu: &dyn Gpu,
        (width, height, pages): (i32, i32, i32),
        most: u32,
    ) -> Result<(), Error> {
        let pages = u32::try_from(pages).unwrap_or(0);
        let Some(size) = atlas_size(width, height, most).filter(|_| (1..=MAX_PAGES).contains(&pages)) else {
            return Err("glyph atlas: a positive size and 1 to 256 pages expected".into());
        };
        let image = gpu.atlas(ArrayFormat::R8, size, Some(pages))?;

        self.glyphs = Some(GlyphAtlas { image, size, pages });

        Ok(())
    }

    /// A region of a page of the glyph atlas: `width` × `height` bytes at (`x`, `y`) of the page
    pub fn update_glyph_page(
        &self,
        gpu: &dyn Gpu,
        page: i32,
        (x, y, width, height): (i32, i32, i32, i32),
        data: &[u8],
    ) {
        let Some(atlas) = &self.glyphs else {
            return;
        };
        let Some(len) = region_bytes(width, height, 1) else {
            return;
        };
        let Ok(page) = u32::try_from(page) else {
            return;
        };

        if data.len() >= len && page < atlas.pages && region_fits(x, y, width, height, atlas.size) {
            gpu.write_region(
                &atlas.image,
                page,
                (x as u32, y as u32),
                (width as u32, height as u32),
                &data[..len],
            );
        }
    }

    /// The icon atlas shared by the symbol layers: `width` × `height` RGBA texels, premultiplied, made again empty in
    /// `gpu`'s memory, `most` the GPU's largest texture
    ///
    /// # Errors
    ///
    /// A size not positive or past the GPU's largest texture, or no image of that size
    pub fn set_icon_atlas(&mut self, gpu: &dyn Gpu, (width, height): (i32, i32), most: u32) -> Result<(), Error> {
        let Some(size) = atlas_size(width, height, most) else {
            return Err("icon atlas: a positive size expected".into());
        };
        let image = gpu.atlas(ArrayFormat::Rgba8, size, None)?;

        self.icons = Some(IconAtlas { image, size });

        Ok(())
    }

    /// A region of the icon atlas: `width` × `height` RGBA texels (premultiplied) at (`x`, `y`)
    pub fn update_icon_atlas(&self, gpu: &dyn Gpu, (x, y, width, height): (i32, i32, i32, i32), data: &[u8]) {
        let Some(atlas) = &self.icons else {
            return;
        };
        let Some(len) = region_bytes(width, height, 4) else {
            return;
        };

        if data.len() >= len && region_fits(x, y, width, height, atlas.size) {
            gpu.write_region(
                &atlas.image,
                0,
                (x as u32, y as u32),
                (width as u32, height as u32),
                &data[..len],
            );
        }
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

/// Places the labels of `layers`' symbol layers for `camera` at once, from the top layer down (a label shows only where
/// none placed before it does), over `relief`, and shows the placement: the frame's placement of a backend without one
/// over several frames. Whether a layer waits for what it places (a frame to ask for)
pub fn place_labels<L: LayerState + ?Sized, C>(
    layers: &mut crate::map::Layers<L, C>,
    camera: &Camera,
    relief: Option<(&dyn TilePool, f32)>,
    grid: &mut collision::Grid,
) -> bool {
    let view = camera.view();
    let mut waiting = false;

    grid.reset(camera.width, camera.height);
    with_scene((camera, &view), relief, |scene| {
        for (_, slot) in layers.iter_mut().rev() {
            if let Slot::Layer(layer) = slot
                && let Some(symbols) = layer.scene_mut().and_then(|scene| scene.downcast_mut::<SymbolLayer>())
            {
                waiting |= symbols.labels.place(scene, grid, true);
            }
        }
    });

    waiting
}
