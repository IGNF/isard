//! The application's map drawn without a window on wgpu (`isard_native::NativeMap`), with what the picture tests alone
//! ask of it: the layers and the settings the application has no option for, given as the page gives them.

#![expect(
    clippy::too_many_arguments,
    reason = "the page's own calls, whose parameters are these"
)]

use glam::{DVec2, DVec3};
use isard_analysis::visibility::clip::PlacedVolume;
use isard_graphic_engine::renderer::custom::CustomMaterial;
use isard_graphic_engine::renderer::ground::Look;
use isard_graphic_engine::renderer::ground_pages::{AltitudeRange, Cut};
use isard_graphic_engine::renderer::overlay::DrapeStyle;
use isard_graphic_engine::renderer::picking::Hit;
use isard_graphic_engine::scene::polylines::Polylines;
use isard_graphic_engine::scene::shapes::Polygons;
use isard_graphic_engine::streaming::budgets::LoadingProfile;
use isard_layers::city::extrusion::ExtrusionLayer;
use isard_layers::city::extrusion::{Roofs, metres_per_unit};
use isard_layers::city::native::decode_images;
use isard_layers::city::tiles3d::layer::{FeatureColors, Tiles3dHost, Tiles3dLayer, Tiles3dOptions, Tiles3dStats};
use isard_layers::city::volumes::VolumeLayer;
use isard_layers::city::volumes::shapes::{Shapes, VolumeFeatures};
use isard_layers::custom::CustomLayer;
use isard_layers::feature_layers::circles::CircleLayer;
use isard_layers::feature_layers::lines::LineLayer;
use isard_layers::fields::layer::FlowLayer;
use isard_layers::imagery::layer::{NewPlace, PanoramaSet, SceneImage};
use isard_layers::imagery::read::CameraCalibration;
use isard_layers::labels::layer::SymbolLayer;
use isard_layers::layered_map::feature_tables::with_features;
use isard_layers::layered_map::host::LayersHost;
use isard_layers::layered_map::view::Swipe;
use isard_layers::lidar::layer::{
    FilesSource, PointCloudCrs, PointCloudInfo, PointCloudLayer, PointCloudStats, Resolve,
};
use isard_layers::lidar::pick::PointCloudPoint;
use isard_layers::lidar::style::PointCloudStyle;
use isard_layers::maplibre_style::json::Json;
use isard_layers::networks::layer::NetworkLayer;
use isard_layers::networks::style::NetworkStyle;
use isard_layers::relief::encodings::Encoding;
use isard_layers::relief::ground_layer::GroundLayer;
use isard_layers::vector_tiles::drawn::VectorLayer;
use isard_layers::vector_tiles::layer::Group;
use isard_layers::vector_tiles::source::VectorTileSource;
use isard_layers::xyz::file_grid::FileGrid;
use isard_layers::xyz::grid::GridSource;
use isard_layers::xyz::layer::{RasterLayer, RasterOptions, UNCLIPPED, raster_mut};
use isard_layers::xyz::mask::{DataMask, Mask};
use isard_layers::xyz::native::{Image, Native, TileLoader};
use isard_map::camera::sunlight;
use isard_map::time::feature_time::FeatureTime;
use isard_native::{NativeBackend as _, NativeMap, PickAnswer};
use isard_rhi::encode::Backend as _;
use isard_rhi::memory::{Gpu, ImageSource};
use isard_rhi::wgpu::frame::Wgpu;
use isard_rhi::wgpu::memory::{Mapped, map_to_read};
use isard_system::Tasks;
use std::ops::{Deref, DerefMut};
use std::rc::Rc;

/// The application's map on wgpu, without a window
pub struct WgpuMap(NativeMap<Wgpu>);

impl Deref for WgpuMap {
    type Target = NativeMap<Wgpu>;

    fn deref(&self) -> &NativeMap<Wgpu> {
        &self.0
    }
}

impl DerefMut for WgpuMap {
    fn deref_mut(&mut self) -> &mut NativeMap<Wgpu> {
        &mut self.0
    }
}

/// The frames, the camera and the settings of the map
impl WgpuMap {
    /// The map of the pictures' size with nothing on it, `redraw` called when it needs a frame; an error without an
    /// adapter
    pub fn headless(redraw: Rc<dyn Fn()>) -> Result<Self, String> {
        let size = (super::scenes::comparison::WIDTH, super::scenes::comparison::HEIGHT);

        Ok(Self(NativeMap::new(Wgpu::headless(size, true)?, size, 1.0, redraw)))
    }

    /// Draws a frame; whether something still loads
    pub fn render(&mut self) -> bool {
        self.draw_frame(None).expect("a frame drawn")
    }

    /// Asks what is under a screen point, within `radius` CSS pixels of it
    pub fn request_pick(&mut self, x: f64, y: f64, radius: Option<f64>, only: Option<Box<[u32]>>) -> u32 {
        self.0.request_pick((x, y), radius.unwrap_or(0.0), only.map(Vec::from))
    }

    /// The answer to a picking request, once there
    pub fn take_pick(&mut self, id: u32) -> Option<PickAnswer> {
        self.0.take_pick(id)
    }

    pub fn set_max_pitch(&mut self, max: f64) {
        self.map_view.layered.map.nav.camera.set_max_pitch(max);
    }

    /// The sun where it stands (degrees), its shadows' opacity, the night under it
    pub fn set_sun(&mut self, azimuth: f64, altitude: f64, opacity: f32, night: f32) {
        self.0.set_sun(sunlight::sunlight(azimuth, altitude, opacity, night));
    }

    pub fn set_loading(&mut self, loading: LoadingProfile) {
        self.map_view.layered.map.loading = loading;
    }

    /// The relief of `terrain`'s options, its tiles drawn by `loaders`
    pub fn set_terrain(&mut self, terrain: &str, loaders: Vec<TileLoader>) -> Result<(), String> {
        self.set_terrain_of(terrain, loaders, Vec::new())
    }

    /// The relief of `terrain`'s options, the grids of its files `file_grids`, by the index the options give them
    pub fn set_terrain_of_files(&mut self, terrain: &str, file_grids: Vec<GridSource<Native>>) -> Result<(), String> {
        let file_grids = file_grids
            .into_iter()
            .filter_map(|grid| match grid {
                GridSource::File(grid) => Some(grid),
                GridSource::Known(_) => None,
            })
            .collect();

        self.set_terrain_of(terrain, Vec::new(), file_grids)
    }

    fn set_terrain_of(
        &mut self,
        terrain: &str,
        loaders: Vec<TileLoader>,
        file_grids: Vec<Rc<FileGrid<Native>>>,
    ) -> Result<(), String> {
        let map = &mut self.0;
        let redraw = map.map_view.redraw.clone();

        isard_layers::relief::layer::set_terrain(
            &mut map.map_view.layered.map,
            map.backend.memory(),
            Some(terrain),
            loaders,
            file_grids,
            redraw,
        )
        .map(|_credits| ())
    }

    /// The relief's altitude at a position, metres; None where none of its tiles is loaded
    pub fn elevation_at(&self, lon: f64, lat: f64) -> Option<f64> {
        self.0.map_view.layered.map.elevation_at(lon, lat)
    }

    /// The top of what stands at a position, metres above the relief, measured by drawing the scene from above
    pub fn surface_at(&mut self, lon: f64, lat: f64) -> Option<f64> {
        let now = isard_system::platform::now();
        let map = &mut self.0;

        if map.map_view.poll_probe(map.backend.memory(), now) {
            (map.map_view.redraw)();
        }

        let relief = isard_map::ground::relief_ground(&map.map_view.layered.map.terrain);
        let probe = map.map_view.probe.get_or_insert_with(Default::default);
        let ground = map.map_view.layered.probed_ground(&relief);

        probe.surface_at((lon, lat), ground, now).0
    }

    /// An effect over the frame: its WGSL, its order, whether it reads the scene's depth and the features' ids
    pub fn add_effect(&mut self, wgsl: &str, order: f64, depth: bool, ids: bool) -> u32 {
        let map = &mut self.0;
        let id = map.effects.add(map.backend.memory(), wgsl, (order, depth, ids));

        map.map_view
            .renderer
            .get_mut()
            .make_effect(&map.backend, id, wgsl)
            .expect("the effect's pipeline");
        map.effects.set_compiled(id);

        id
    }

    pub fn set_effect_values(&mut self, id: u32, values: &[f32]) {
        self.effects.set_values(id, values);
    }

    /// The memory of the GPU, beside the layer `id` it changes
    fn with_layer<T: 'static, R>(&mut self, id: u32, change: impl FnOnce(&mut T, &dyn Gpu) -> R) -> Option<R> {
        let map = &mut self.0;
        let layer = map.map_view.layered.map.layers.layer_of_mut::<T>(id)?;

        Some(change(layer, map.backend.memory()))
    }

    pub fn set_swipe(&mut self, x: f64, right: bool, layers: &[u32], others: &[u32]) {
        self.map_view.swipe = (x.is_finite() && !(layers.is_empty() && others.is_empty())).then(|| Swipe {
            x,
            right,
            layers: layers.to_vec(),
            others: others.to_vec(),
        });
        (self.map_view.redraw)();
    }

    pub fn set_projection(&mut self, globe: bool, plane: Option<u32>) {
        let camera = &mut self.map_view.layered.map.nav.camera;

        camera.globe = globe;
        camera.plane = plane.and_then(isard_geodesy::projection::Projection::from_epsg);
    }

    /// The layers cut by `volume`; whole without one
    pub fn clip_by(&mut self, volume: Option<PlacedVolume>) {
        self.map_view.layered.clip_volume = volume;
    }

    pub fn show_viewshed(&mut self, json: Option<&str>) -> Result<(), String> {
        self.map_view.layered.set_viewshed(json)
    }
}

/// The raster layers
impl WgpuMap {
    pub fn add_raster(
        &mut self,
        url: String,
        min_z: Option<u8>,
        max_z: Option<u8>,
        opacity: f32,
        saturation: f32,
        size: Option<i32>,
        loader: Option<TileLoader>,
        ground: Option<bool>,
        grid: Option<GridSource<Native>>,
    ) -> u32 {
        let (grid, cog) = match grid {
            Some(GridSource::Known(grid)) => (Some(grid), None),
            Some(GridSource::File(file)) => (None, Some(file)),
            None => (None, None),
        };
        let (grid_min, grid_max) = grid.as_ref().map_or((0, 19), |grid| grid.zooms());
        let options = RasterOptions {
            url,
            min_z: min_z.unwrap_or(grid_min),
            max_z: max_z.unwrap_or(grid_max),
            ground: ground.unwrap_or(true),
            relief: None,
            body: isard_geodesy::body::Body::default(),
            size: size.unwrap_or(256),
            loader,
            grid,
            cog,
            blank: Rc::from([]),
        };
        let look = Look {
            opacity,
            saturation,
            clip: UNCLIPPED,
        };

        self.0.add_raster(options, look)
    }

    fn raster_mut(&mut self, id: u32) -> Option<&mut RasterLayer<Native>> {
        raster_mut(&mut self.map_view.layered.map.layers, id)
    }

    pub fn set_raster_style(&mut self, id: u32, opacity: f32, saturation: f32) {
        if let Some(layer) = self.raster_mut(id) {
            layer.look_mut().opacity = opacity;
            layer.look_mut().saturation = saturation;
        }
    }

    pub fn set_raster_mask(&mut self, id: u32, coordinates: &[f64], lengths: &[u32], rings: &[u32], outside: bool) {
        if let Some(layer) = self.raster_mut(id) {
            layer.set_mask((!lengths.is_empty()).then(|| Mask::new(coordinates, lengths, rings, outside)));
        }
    }

    /// The raster cut by the data of raster `by`: where it has some, or where its altitudes lie in `range`
    pub fn set_raster_data_mask(
        &mut self,
        id: u32,
        by: Option<u32>,
        outside: bool,
        range: Option<Vec<f64>>,
        mapbox: bool,
    ) {
        let encoding = if mapbox { Encoding::Mapbox } else { Encoding::Terrarium };
        let altitudes = range.map(|range| AltitudeRange {
            weights: encoding.weights().map(|weight| weight as f32),
            range: [range[0] as f32, range[1] as f32],
        });

        if let Some(layer) = self.raster_mut(id) {
            layer.set_data_mask(by.map(|by| DataMask {
                by,
                cut: Cut { outside, altitudes },
            }));
        }
    }

    /// Layer `id`'s faces draped with a raster layer
    pub fn set_drape(&mut self, id: u32, raster: Option<u32>, all_faces: bool, opacity: f32) {
        let layers = &mut self.map_view.layered.map.layers;

        if let Some((_, layer)) = layers.iter_mut().find(|(i, _)| *i == id) {
            layer.set_drape(raster.map(|raster| DrapeStyle {
                raster,
                all_faces,
                opacity,
            }));
        }
    }
}

/// The feature layers: circles, fills, lines, volumes, networks, extrusions, symbols
impl WgpuMap {
    pub fn set_feature_style(&mut self, id: u32, style: &[f32], key: Option<u32>) {
        let map = &mut self.0;

        with_features(&mut map.map_view.layered.map.layers, id, key, |features| {
            features.set_style(map.backend.memory(), style);
        });
    }

    pub fn add_fills(
        &mut self,
        points: &[f64],
        ring_start: &[u32],
        polygon_start: &[u32],
        feature: &[u32],
        feature_count: usize,
    ) -> Result<u32, String> {
        self.0
            .add_fills(points, (ring_start, polygon_start), feature, feature_count)
    }

    pub fn add_lines(
        &mut self,
        points: &[f64],
        start: &[u32],
        feature: &[u32],
        feature_count: usize,
        heights: Option<Vec<f64>>,
        reference: isard_map::ground::AltitudeReference,
    ) -> Result<u32, String> {
        let geometry = Polylines { points, start, feature };
        let heights = heights.unwrap_or_default();
        let scene = LineLayer::new(self.backend.memory(), &geometry, (&heights, reference), feature_count)?;
        Ok(self.add_layer(scene))
    }

    pub fn add_circles(&mut self, points: &[f64], feature: &[u32], feature_count: usize) -> Result<u32, String> {
        let layer = CircleLayer::new(self.backend.memory(), (points, feature), feature_count)?;

        Ok(self.add_layer(layer))
    }

    pub fn add_volumes(
        &mut self,
        polygon_points: &[f64],
        ring_start: &[u32],
        polygon_start: &[u32],
        polygon_feature: &[u32],
        points: &[f64],
        point_feature: &[u32],
        line_points: &[f64],
        line_start: &[u32],
        line_feature: &[u32],
        radius: &[f64],
        width: &[f64],
        feature_count: usize,
    ) -> Result<u32, String> {
        let pairs =
            |numbers: &[f64]| -> Vec<DVec2> { numbers.as_chunks::<2>().0.iter().map(|&p| DVec2::from(p)).collect() };
        let shapes = Shapes::of(
            &isard_geodesy::body::Body::EARTH,
            &VolumeFeatures {
                polygon_points: &pairs(polygon_points),
                ring_start,
                polygon_start,
                polygon_feature,
                points: &pairs(points),
                point_feature,
                line_points: &pairs(line_points),
                line_start,
                line_feature,
                radius,
                width,
            },
        );
        let none = Polygons {
            points: &[],
            ring_start: &[0],
            polygon_start: &[0],
        };
        let mut layer = VolumeLayer::new(self.gpu(), &none, &[], feature_count)?;

        layer.set_shapes(self.gpu(), shapes);

        Ok(self.add_layer(layer))
    }

    pub fn set_volume_heights(&mut self, id: u32, heights: &[f32]) {
        self.with_layer(id, |layer: &mut VolumeLayer, gpu| layer.set_heights(gpu, heights));
    }

    pub fn add_network_at(
        &mut self,
        mercator: &[f64],
        edges: &[u32],
        lines: Option<(&[u32], &[f64])>,
    ) -> Result<u32, String> {
        let layer = NetworkLayer::new(self.backend.memory(), mercator, edges, lines)?;

        Ok(self.add_layer(layer))
    }

    pub fn style_network(&mut self, id: u32, style: &NetworkStyle) {
        self.with_layer(id, |layer: &mut NetworkLayer, gpu| layer.set_style(gpu, style));
    }

    pub fn set_network_values(&mut self, id: u32, values: Option<&[f32]>) {
        self.with_layer(id, |layer: &mut NetworkLayer, gpu| {
            layer.set_values(gpu, values).expect("a value a node");
        });
    }

    pub fn add_extrusions(&mut self) -> u32 {
        let layer = ExtrusionLayer::new(self.backend.memory());

        self.add_layer(layer)
    }

    pub fn set_extrusion_batch(
        &mut self,
        id: u32,
        key: u32,
        points: &[f64],
        ring_start: &[u32],
        polygon_start: &[u32],
        feature: &[u32],
        feature_count: usize,
    ) -> Result<(), String> {
        let points = isard_graphic_engine::scene::points(points);
        let polygons = Polygons {
            points: &points,
            ring_start,
            polygon_start,
        };
        let roofs = Roofs {
            metres: metres_per_unit(&points),
            ..Roofs::default()
        };

        self.with_layer(id, |layer: &mut ExtrusionLayer, gpu| {
            layer.set_batch(gpu, key, (&polygons, feature, feature_count), roofs)
        })
        .transpose()?;

        Ok(())
    }

    pub fn set_facades(&mut self, id: u32, on: bool) {
        if let Some(layer) = self.layer_mut::<ExtrusionLayer>(id) {
            layer.facades = on;
        } else if let Some(layer) = self.layer_mut::<VectorLayer>(id) {
            layer.facades = on;
        }
    }

    pub fn remove_extrusion_batch(&mut self, id: u32, key: u32) {
        if let Some(layer) = self.layer_mut::<ExtrusionLayer>(id) {
            layer.remove_batch(key);
        }
    }

    pub fn add_glyphs(&mut self, fonts: &[String], glyphs: &[u32], bitmaps: &[u8]) -> Vec<i32> {
        self.map_view.layered.map.atlases.add_glyphs(fonts, glyphs, bitmaps)
    }

    pub fn set_symbols(
        &mut self,
        id: u32,
        anchors: &[f64],
        boxes: &[f32],
        styles: &[f32],
        quads: &[f32],
        paths: &[f64],
    ) -> Result<(), String> {
        self.with_layer(id, |layer: &mut SymbolLayer, gpu| {
            layer.set_labels(gpu, (anchors, boxes, styles), quads, paths)
        })
        .transpose()
        .map(|_| ())
    }

    pub fn set_symbol_layer(
        &mut self,
        id: u32,
        size: &[f32],
        opacity: &[f32],
        min_zoom: f64,
        max_zoom: f64,
        visible: bool,
        occluded: bool,
    ) {
        if let Some(layer) = self.layer_mut::<SymbolLayer>(id) {
            layer.set_style((size, opacity), (min_zoom, max_zoom), (visible, occluded));
        }
    }
}

/// The vector tiles
impl WgpuMap {
    pub fn set_vector_layer_opacity(&mut self, id: u32, opacity: f32) {
        if let Some(layer) = self.map_view.layered.map.layers.layer_of_mut::<VectorLayer>(id) {
            layer.set_opacity(opacity);
        }
        (self.map_view.redraw)();
    }

    pub fn set_vector_layer_under(&mut self, id: u32, under: u32) {
        if let Some(layer) = self.map_view.layered.map.layers.layer_of_mut::<VectorLayer>(id) {
            layer.under = under as usize;
        }
        (self.map_view.redraw)();
    }

    pub fn set_vector_layer_pickable(&mut self, id: u32, pickable: bool) {
        if let Some(layer) = self.map_view.layered.map.layers.layer_of_mut::<VectorLayer>(id) {
            layer.pickable = pickable;
        }
        (self.map_view.redraw)();
    }

    pub fn vector_tile_arrived(
        &mut self,
        id: u32,
        key: u32,
        packed: Box<[u64]>,
        places: Vec<f32>,
    ) -> Result<bool, String> {
        let (vector_tiles, layers) = self.vector_tiles();
        let taken = vector_tiles
            .arrived(layers, id, key, packed, places)
            .map_err(|e| format!("isard: vectorTileArrived: {e}"))?;

        (self.map_view.redraw)();

        Ok(taken)
    }

    pub fn set_vector_tile_loading(&mut self, id: u32, max_zoom: u8, reach: f64) {
        let source = VectorTileSource::new(max_zoom);

        let (vector_tiles, layers) = self.vector_tiles();

        vector_tiles.set_source(layers, id, source, reach);
        (self.map_view.redraw)();
    }

    pub fn vector_tiles_drawn(&self, id: u32) -> Vec<u32> {
        self.layer::<VectorLayer>(id)
            .map(|layer| layer.drawn().to_vec())
            .unwrap_or_default()
    }

    pub fn vector_tile_keys(&self, id: u32) -> Vec<u32> {
        let Some(layer) = self.layer::<VectorLayer>(id) else {
            return Vec::new();
        };
        let tree = layer.streaming.tree();

        layer
            .drawn()
            .iter()
            .flat_map(|&node| {
                let (z, x, y) = isard_map::camera::tiles::key_tile(tree.key(node));

                [u32::from(z), x, y]
            })
            .collect()
    }

    pub fn set_vector_paint_property(&mut self, id: u32, layer: &str, name: &str, value: &str) -> Result<(), String> {
        self.set_vector_property(id, (Group::Paint, layer, name), value)
    }

    pub fn set_vector_layout_property(&mut self, id: u32, layer: &str, name: &str, value: &str) -> Result<(), String> {
        self.set_vector_property(id, (Group::Layout, layer, name), value)
    }

    fn set_vector_property(&mut self, id: u32, property: (Group, &str, &str), value: &str) -> Result<(), String> {
        let value = Json::parse(value).map_err(|e| format!("the value is not JSON (byte {})", e.at))?;
        let (vector_tiles, layers) = self.vector_tiles();

        vector_tiles.set_property(layers, id, property, value)
    }
}

/// The 3D Tiles and the point clouds
impl WgpuMap {
    pub fn set_tiles3d_tasks(&mut self, host: Box<dyn Tasks>) {
        self.map_view.layered.tiles3d_tasks.borrow_mut().set_host(host);
    }

    pub fn add_tiles3d(
        &mut self,
        url: String,
        max_error: f64,
        geoid: Option<bool>,
        compress_textures: Option<bool>,
        splats: Option<String>,
    ) -> Result<u32, String> {
        let splats = splats
            .map(|json| isard_layers::city::splats::Placement::from_json(&json))
            .transpose()?;
        let options = Tiles3dOptions {
            url,
            max_error,
            geoid: geoid.unwrap_or(false),
            compress_textures: compress_textures.unwrap_or(true),
            splats,
        };
        let host = Tiles3dHost {
            tasks: self.map_view.layered.tiles3d_tasks.clone(),
            decode_images: Some(Rc::new(decode_images)),
            host: Rc::new(LayersHost::<Native>::new(self.map_view.redraw.clone())),
        };

        Ok(self.add_layer(Tiles3dLayer::new(options, host)))
    }

    pub fn set_tiles3d_feature_colors(&mut self, id: u32, colors: Option<FeatureColors>) {
        if let Some(layer) = self.layer_mut::<Tiles3dLayer>(id) {
            layer.set_feature_colors(colors);
        }
    }

    pub fn set_tiles3d_feature_time(&mut self, id: u32, time: Option<FeatureTime>) {
        if let Some(layer) = self.layer_mut::<Tiles3dLayer>(id) {
            layer.set_feature_time(time);
        }
    }

    /// Whether other features of the 3D Tiles layer stand at `now` than those drawn
    pub fn set_tiles3d_time(&mut self, id: u32, now: f64) -> bool {
        self.layer_mut::<Tiles3dLayer>(id)
            .is_some_and(|layer| layer.set_time(now))
    }

    pub fn tiles3d_stats(&self, id: u32) -> Option<Tiles3dStats> {
        self.layer::<Tiles3dLayer>(id).map(|layer| layer.stats)
    }

    pub fn set_point_cloud_tasks(&mut self, host: Box<dyn Tasks>) {
        self.map_view.layered.point_cloud_tasks.borrow_mut().set_host(host);
    }

    pub fn add_point_cloud(&mut self, url: Option<String>, crs: (Resolve, PointCloudCrs)) -> Result<u32, String> {
        let host = Rc::new(LayersHost::<Native>::new(self.map_view.redraw.clone()));
        let tasks = self.map_view.layered.point_cloud_tasks.clone();
        let layer = PointCloudLayer::new(self.gpu(), url, crs, tasks, host)?;

        Ok(self.map_view.layered.map.layers.add(Box::from(layer)))
    }

    pub fn set_point_cloud_files(&mut self, id: u32, source: FilesSource, min_zoom: u32) {
        if let Some(layer) = self.layer_mut::<PointCloudLayer>(id) {
            layer.set_files(source, min_zoom);
        }
    }

    pub fn set_point_cloud_style(&mut self, id: u32, style: &PointCloudStyle) {
        self.with_layer(id, |layer: &mut PointCloudLayer, gpu| layer.set_style(gpu, style));
    }

    pub fn point_cloud_stats(&self, id: u32) -> Option<PointCloudStats> {
        self.layer::<PointCloudLayer>(id).map(PointCloudLayer::stats)
    }

    pub fn point_cloud_info(&self, id: u32) -> Option<PointCloudInfo> {
        self.layer::<PointCloudLayer>(id).and_then(PointCloudLayer::info)
    }

    pub fn point_cloud_files(&self, id: u32) -> Vec<String> {
        self.layer::<PointCloudLayer>(id)
            .map(PointCloudLayer::files)
            .unwrap_or_default()
    }

    /// The point `hit` of a point cloud, its vertex read back from the GPU's memory
    pub fn point_cloud_point(&self, hit: &Hit) -> Option<PointCloudPoint> {
        let cloud = self.layer::<PointCloudLayer>(hit.layer)?;
        let (vertices, offset, size) = cloud.picked_vertex(hit)?;
        let (memory, device) = (self.backend.shared(), &self.backend.device);
        let read = device.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("the vertex of a point"),
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());

        encoder.copy_buffer_to_buffer(memory.objects().buffer(vertices), offset, &read, 0, size);
        device.queue.submit([encoder.finish()]);

        let mapped = Mapped::default();

        map_to_read(&read, &mapped);
        device.finish().expect("the GPU's answer");

        let bytes = read.slice(..).get_mapped_range().expect("the vertex mapped").to_vec();

        cloud.point(hit, &bytes)
    }

    fn layer<T: 'static>(&self, id: u32) -> Option<&T> {
        self.map_view.layered.map.layers.layer_of(id)
    }
}

/// The images in the scene, the flows, the custom layers
impl WgpuMap {
    /// An image in the scene, its place and its picture to come: its number
    pub fn add_scene_image(&mut self) -> Result<usize, String> {
        let image = SceneImage::new(self.gpu())?;

        self.scene_images.push(image);

        Ok(self.scene_images.len() - 1)
    }

    pub fn set_scene_image_place(&mut self, index: usize, place: NewPlace) -> Result<(), String> {
        let map = &mut self.0;

        map.scene_images[index].set_place(map.backend.memory(), place)
    }

    pub fn set_scene_image_frame(&mut self, index: usize, rgba: &[u8], size: (u32, u32)) {
        let map = &mut self.0;
        let layered = &map.map_view.layered.map;
        let image = &mut map.scene_images[index];

        image
            .copy(map.backend.memory(), ImageSource::Rgba(rgba), size)
            .expect("the image copied");
        // A projector's angle of view up follows its image's width and height
        if let Some(camera) = image.camera(&|[lon, lat]| layered.elevation_at(lon, lat)) {
            image.aim(&camera);
        }
    }

    /// A panorama of one image, seen from its place (longitude, latitude, height) within `radius` metres
    pub fn add_panorama(
        &mut self,
        (place, rotation): ((f64, f64, f64), &[f64]),
        camera: CameraCalibration,
        radius: f64,
        image: &Image,
    ) -> Result<(), String> {
        let mut set = PanoramaSet::default();

        set.show(self.gpu(), place, rotation, &[camera], radius)?;
        set.set_image(self.gpu(), 0, ImageSource::Rgba(image.pixels()), image.dimensions())?;
        self.panoramas.push(set);

        Ok(())
    }

    pub fn add_flow(&mut self, particles: usize, trail: usize) -> Result<u32, String> {
        let layer = FlowLayer::new(self.gpu(), particles, trail)?;

        Ok(self.add_layer(layer))
    }

    pub fn flow_mut(&mut self, id: u32) -> Option<&mut FlowLayer> {
        self.layer_mut(id)
    }

    /// The particles of flow layer `id` moved by `seconds`; whether they moved
    pub fn step_flow(&mut self, id: u32, seconds: f64) -> bool {
        let camera = self.map_view.layered.map.nav.camera.clone();

        self.with_layer(id, |layer: &mut FlowLayer, gpu| layer.step(gpu, seconds, &camera))
            .unwrap_or(false)
    }

    pub fn add_wgsl_layer(&mut self, material: CustomMaterial, anchor: DVec3) -> Result<u32, String> {
        let layer = CustomLayer::new(self.backend.memory(), material, anchor)?;

        Ok(self.add_layer(layer))
    }

    pub fn wgsl_layer_mut(&mut self, id: u32) -> Option<(&mut CustomLayer, &dyn Gpu)> {
        let map = &mut self.0;
        let layer = map.map_view.layered.map.layers.layer_of_mut::<CustomLayer>(id)?;

        Some((layer, map.backend.memory()))
    }

    /// A ground layer of `code` with `uniforms` (each a name and its WGSL type), its offsets from `anchor`, inside
    /// `bounds` (Mercator)
    pub fn add_ground(
        &mut self,
        code: &str,
        uniforms: &[(&str, &str)],
        anchor: DVec2,
        bounds: (DVec2, DVec2),
    ) -> Result<u32, String> {
        let uniforms: Vec<(String, String)> = uniforms
            .iter()
            .map(|&(name, kind)| (name.to_owned(), kind.to_owned()))
            .collect();
        let circumference = self.map_view.layered.map.nav.camera.body.circumference();
        let layer = GroundLayer::new(self.backend.memory(), (code, &uniforms), circumference, anchor, bounds)?;

        Ok(self.add_layer(layer))
    }

    pub fn ground_layer_mut(&mut self, id: u32) -> Option<(&mut GroundLayer, &dyn Gpu)> {
        let map = &mut self.0;
        let layer = map.map_view.layered.map.layers.layer_of_mut::<GroundLayer>(id)?;

        Some((layer, map.backend.memory()))
    }
}
