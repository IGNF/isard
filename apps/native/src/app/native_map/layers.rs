//! The layers the application adds to its map, through the layers' own types (`isard_layers`), and their styles

use super::NativeMap;
use crate::app::backend::NativeBackend;
use isard_graphic_engine::renderer::ground::Look;
use isard_graphic_engine::scene::polylines::Polylines;
use isard_graphic_engine::scene::shapes::Polygons;
use isard_layers::feature_layers::fills::FillLayer;
use isard_layers::feature_layers::lines::LineLayer;
use isard_layers::feature_layers::style::{FeatureStyle, StyledFeatures};
use isard_layers::labels::features::{FeatureLabels, Labelling, Rings, label_features};
use isard_layers::labels::layer::SymbolLayer;
use isard_layers::labels::placement::SymbolStyle;
use isard_layers::layered_map::Layers;
use isard_layers::layered_map::feature_tables::with_features;
use isard_layers::maplibre_style::json::Json;
use isard_layers::maplibre_style::sprites::Sprites;
use isard_layers::vector_tiles::drawn::VectorLayer;
use isard_layers::vector_tiles::loading::VectorTileLoading;
use isard_layers::xyz::layer::{RasterLayer, RasterOptions};
use isard_layers::xyz::native::Native;
use isard_map::ground::AltitudeReference;
use isard_map::map::failures::LayerFailures;
use isard_map::map::layer::Layer;
use isard_map::map::layers::Rank;
use isard_system::platform;
use std::collections::BTreeSet;

/// Where the glyph ranges the labels' texts need are read: a font's name and a range's first code point, the bytes of
/// its file (none for a range not found)
pub type GlyphSource<'a> = &'a mut dyn FnMut(&str, u32) -> Option<Vec<u8>>;

impl<B: NativeBackend> NativeMap<B> {
    /// Adds a layer over those of the map; its id
    pub fn add_layer(&mut self, layer: impl Layer + 'static) -> u32 {
        self.map_view.layered.map.layers.add(Box::new(layer))
    }

    /// Layer `id`, if it is a `T`
    pub fn layer_mut<T: 'static>(&mut self, id: u32) -> Option<&mut T> {
        self.map_view.layered.map.layers.layer_of_mut(id)
    }

    /// Adds a raster layer looking as `look` says, on the map's body, its polar caps drawn on the globe; its id
    pub fn add_raster(&mut self, options: RasterOptions<Native>, look: Look) -> u32 {
        let options = RasterOptions {
            body: self.map_view.layered.map.nav.camera.body,
            ..options
        };
        let mut layer = RasterLayer::new(self.backend.memory(), options, look, self.map_view.redraw.clone());

        layer.set_caps(self.backend.memory(), self.grid.clone());
        self.add_layer(layer)
    }

    /// The labels of a GeoJSON symbol layer's features (`isard_layers::labels::features::label_features`), `features`
    /// and `images` JSON texts; the glyph ranges their texts need are read from `glyphs` first, a range not found
    /// leaving its characters blank
    ///
    /// # Errors
    ///
    /// When the JSON is malformed, or ranges still miss after they were read
    pub fn label_features(
        &mut self,
        (features, images): (&str, &str),
        glyphs: GlyphSource<'_>,
    ) -> Result<FeatureLabels, String> {
        let read = |json: &str| Json::parse(json).map_err(|e| format!("labels: JSON malformed at {}", e.at));
        let (features, images) = (read(features)?, read(images)?);

        // Once to know the ranges missing, once with them
        for _ in 0..2 {
            let map = &mut self.map_view.layered;

            match label_features(
                (&features, &Rings::default()),
                &images,
                &map.fonts,
                &mut map.map.atlases.glyphs,
                0.0,
            ) {
                Labelling::Labelled(labels) => return Ok(labels),
                Labelling::GlyphsMissing(ranges) => {
                    for (font, start) in ranges {
                        self.add_glyph_range(&font, start, glyphs(&font, start).as_deref());
                    }
                }
            }
        }

        Err("labels: glyph ranges missing".to_owned())
    }

    /// An empty layer of vector tiles, loaded by the map's `vector_tiles`; its id
    pub fn add_vector_tiles(&mut self) -> u32 {
        let layer = VectorLayer::new(self.backend.memory());

        let id = self.add_layer(layer);
        let failures = LayerFailures::new(self.map_view.failures.clone(), id);

        self.map_view.layered.vector_tiles.add(id, failures);

        id
    }

    /// The loading of the map's vector tile layers (their tasks, style, source) and the map's layers it reaches them
    /// in
    pub fn vector_tiles(&mut self) -> (&mut VectorTileLoading, &mut Layers<dyn Layer>) {
        (
            &mut self.map_view.layered.vector_tiles,
            &mut self.map_view.layered.map.layers,
        )
    }

    /// The images of the vector styles' sprites
    pub fn sprites(&mut self) -> &mut Sprites {
        &mut self.map_view.layered.sprites
    }

    /// An empty symbol layer; its id
    ///
    /// # Errors
    ///
    /// When the backend refuses its buffers
    pub fn add_symbols(&mut self) -> Result<u32, String> {
        let layer = SymbolLayer::new(self.backend.memory())?;

        Ok(self.add_layer(layer))
    }

    /// An icon of `width` × `height` RGBA pixels (not premultiplied) packed into the map's icon atlas;
    /// its place, none once the atlas is full
    pub fn add_icon(&mut self, width: u32, height: u32, rgba: &[u8]) -> Option<(u32, u32)> {
        self.map_view.layered.map.atlases.icons.add((width, height), rgba)
    }

    /// A glyph range of a font (its first code point `start`) for the symbol layers' texts, the bytes of its file
    /// (`MapLibre`'s glyph protobuf), none for a range not found: its characters stay blank, as a malformed file's,
    /// which is reported
    pub fn add_glyph_range(&mut self, font: &str, start: u32, bytes: Option<&[u8]>) {
        if let Err(error) = self.map_view.layered.fonts.read((font.to_owned(), start), bytes) {
            platform::warn(&format!("isard: glyphs {font} from {start}: {error}"));
        }
    }

    /// A line layer of `feature_count` features: polylines in Mercator, on the ground; its id
    ///
    /// # Errors
    ///
    /// When the backend refuses its buffers
    pub fn add_lines(&mut self, lines: &Polylines, feature_count: usize) -> Result<u32, String> {
        let layer = LineLayer::new(
            self.backend.memory(),
            lines,
            (&[], AltitudeReference::Ground),
            feature_count,
        )?;

        Ok(self.add_layer(layer))
    }

    /// The dashes of line layer `id`, in line widths
    pub fn set_line_dash(&mut self, id: u32, dash: f32, gap: f32) {
        if let Some(layer) = self.map_view.layered.map.layers.layer_of_mut::<LineLayer>(id) {
            layer.dash = [dash.max(0.0), gap.max(0.0), 0.0, 0.0];
        }
    }

    /// A fill layer of `feature_count` features: polygons by their points (Mercator,
    /// interleaved), the first point of each ring and the first ring of each polygon (one more entry each), the
    /// feature of each polygon; its id
    ///
    /// # Errors
    ///
    /// When the backend refuses its buffers
    pub fn add_fills(
        &mut self,
        points: &[f64],
        (ring_start, polygon_start): (&[u32], &[u32]),
        feature: &[u32],
        feature_count: usize,
    ) -> Result<u32, String> {
        let points = isard_graphic_engine::scene::points(points);
        let polygons = Polygons {
            points: &points,
            ring_start,
            polygon_start,
        };
        let layer = FillLayer::new(self.backend.memory(), &polygons, feature, feature_count)?;

        Ok(self.add_layer(layer))
    }

    /// The style of the features of line or fill layer `id`, `kind` the layer's (`lines`, `fills`) and `style` the
    /// public API's as JSON
    ///
    /// # Errors
    ///
    /// When the style is not read
    pub fn style_features(&mut self, id: u32, kind: &str, style: &str) -> Result<(), String> {
        let style = FeatureStyle::parse(kind, style)?;

        for warning in style.unsupported_warnings(&mut BTreeSet::new()) {
            isard_system::platform::warn(&warning);
        }

        let (ramp, layer) = (style.ramp.clone(), style.layer);
        let gpu = self.backend.memory();
        let mut style = Some(style);

        with_features(&mut self.map_view.layered.map.layers, id, None, |features| {
            let Some(style) = style.take() else { return };
            let mut styled = StyledFeatures::new(features.count);
            let (floats, mask) = styled.set_style(style, 0.0);

            features.set_style(gpu, &floats);
            features.set_mask(gpu, mask);
            features.set_ramp(gpu, ramp.as_ref().map(|r| (r.rgba.as_slice(), r.min, r.max)));
            features.layer = layer;
        });

        Ok(())
    }

    /// The labels of symbol layer `id`
    ///
    /// # Errors
    ///
    /// When the backend refuses its buffers
    pub fn set_symbols(&mut self, id: u32, labels: &FeatureLabels) -> Result<(), String> {
        let memory = self.backend.memory();

        match self.map_view.layered.map.layers.layer_of_mut::<SymbolLayer>(id) {
            Some(layer) => layer.set_labels(
                memory,
                (&labels.anchors, &labels.boxes, &labels.styles),
                &labels.quads,
                &labels.paths,
            ),
            None => Ok(()),
        }
    }

    /// Keeps layer `id` over the layers added after it, under the application's labels (a basemap's labels,
    /// `isard_map::map::layers::Rank::KeptOnTop`), as the page does
    pub fn keep_layer_on_top(&mut self, id: u32) {
        self.map_view.layered.map.layers.set_rank(id, Rank::KeptOnTop);
    }

    /// The style of symbol layer `id`
    pub fn set_symbol_style(&mut self, id: u32, style: &SymbolStyle) {
        if let Some(layer) = self.map_view.layered.map.layers.layer_of_mut::<SymbolLayer>(id) {
            layer.set_style(
                (style.size.as_flattened(), style.opacity.as_flattened()),
                (style.min_zoom, style.max_zoom),
                (style.visible, style.occluded),
            );
        }
    }

    /// Things placed as `options` says into the model layers `models`, their tasks run by `host`
    /// (`isard_layers::layered_map::LayeredMap::add_placed`)
    ///
    /// # Errors
    ///
    /// When the options are not read
    pub fn add_placed(
        &mut self,
        models: Vec<u32>,
        options: &str,
        host: Box<dyn isard_system::Tasks>,
    ) -> Result<(), String> {
        self.map_view.layered.add_placed(models, options, host)?;
        (self.map_view.redraw)();
        Ok(())
    }
}
