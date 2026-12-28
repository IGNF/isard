//! The volume layer on wgpu: its page API. The layer itself, without a GPU, is the scene's
//! (`isard_layers::city::volumes`), drawn from its list by the renderer.

use crate::engine::Engine;
use glam::DVec2;
use isard_geodesy::body::Body;
use isard_graphic_engine::scene::shapes::Polygons;
use isard_layers::city::volumes::VolumeLayer;
use isard_layers::city::volumes::shapes::{CIRCLE_POINTS, Shapes, VolumeFeatures, circle, stretches};
use wasm_bindgen::prelude::*;

/// No polygons: a layer made empty, then given its shapes
const NO_POLYGONS: Polygons<'static> = Polygons {
    points: &[],
    ring_start: &[0],
    polygon_start: &[0],
};

/// The page's features of a volume layer (`VolumeFeatures`): each list of numbers longitude, latitude pairs
#[expect(
    clippy::too_many_arguments,
    reason = "a wasm-bindgen export's arguments: the JavaScript API"
)]
fn shapes_of(
    body: &Body,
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
) -> Shapes {
    let pairs =
        |numbers: &[f64]| -> Vec<DVec2> { numbers.as_chunks::<2>().0.iter().map(|&p| DVec2::from(p)).collect() };

    Shapes::of(
        body,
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
    )
}

/// A closed ring of `points` points round a longitude and latitude of the Earth at `radius` metres, the first one north of it
/// (`shapes::circle`; `CIRCLE_POINTS` by default, a volume's), longitude and latitude pairs
#[wasm_bindgen(js_name = circleRing)]
#[must_use]
pub fn circle_ring(lon: f64, lat: f64, radius: f64, points: Option<usize>) -> Vec<f64> {
    circle(
        &Body::EARTH,
        DVec2::new(lon, lat),
        radius,
        points.unwrap_or(CIRCLE_POINTS),
    )
    .iter()
    .flat_map(|p| [p.x, p.y])
    .collect()
}

#[wasm_bindgen]
impl Engine {
    // Volume layer of `feature_count` features: their polygons, their points as circles of their `radius`, their
    // lines as corridors of their `width` (metres; longitudes and latitudes, the starts with one more entry each),
    // each between its feature's floor and ceiling (`setVolumeHeights`). Throws (to JavaScript) when the features
    // need a table past the GPU's largest texture. (`//`: the `///` comments are copied into the bindings)
    /// Volume layer
    ///
    /// # Errors
    ///
    /// A table too large
    #[wasm_bindgen(js_name = addVolumes)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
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
    ) -> Result<u32, crate::host::Error> {
        let body = self.map_view.layered.map.nav.camera.body;
        let mut layer = VolumeLayer::new(&*self.shared.memory, &NO_POLYGONS, &[], feature_count)?;

        layer.set_shapes(
            &*self.shared.memory,
            shapes_of(
                &body,
                polygon_points,
                ring_start,
                polygon_start,
                polygon_feature,
                points,
                point_feature,
                line_points,
                line_start,
                line_feature,
                radius,
                width,
            ),
        );

        Ok(self.add_layer(Box::new(layer)))
    }

    /// New features of a volume layer, as `addVolumes` takes them
    #[wasm_bindgen(js_name = setVolumes)]
    #[expect(
        clippy::too_many_arguments,
        reason = "a wasm-bindgen export: its arguments are the JavaScript API"
    )]
    pub fn set_volumes(
        &mut self,
        id: u32,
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
    ) {
        let shared = self.shared.clone();
        let body = self.map_view.layered.map.nav.camera.body;

        if let Some(layer) = self.layer_mut::<VolumeLayer>(id) {
            let shapes = shapes_of(
                &body,
                polygon_points,
                ring_start,
                polygon_start,
                polygon_feature,
                points,
                point_feature,
                line_points,
                line_start,
                line_feature,
                radius,
                width,
            );

            layer.set_shapes(&*shared.memory, shapes);
        }
    }

    // Four numbers a feature: floor and ceiling (metres), then what each is above:
    // the ground (0), the sea (1) or the ellipsoid (2)
    /// Floors and ceilings of a volume layer
    #[wasm_bindgen(js_name = setVolumeHeights)]
    pub fn set_volume_heights(&mut self, id: u32, heights: &[f32]) {
        let shared = self.shared.clone();

        if let Some(layer) = self.layer_mut::<VolumeLayer>(id) {
            layer.set_heights(&*shared.memory, heights);
        }
    }

    // Each point of a track (longitude, latitude, metres above the sea)
    // tested against the volumes: for each, the number of features holding it then them; the features shown only
    // (`shown`: one byte a feature, 0 hidden; empty: all)
    /// The features of a volume layer holding each point of a track
    #[wasm_bindgen(js_name = volumesAt)]
    #[must_use]
    pub fn volumes_at(&self, id: u32, track: &[f64], shown: &[u8]) -> Vec<u32> {
        let Some(layer) = self.layer::<VolumeLayer>(id) else {
            return Vec::new();
        };

        let map = &self.map_view.layered.map;

        track
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[lon, lat, altitude]| {
                let ground = map.altitude_above_sea(lon, lat).unwrap_or(0.0);
                let mut found = layer.at(DVec2::new(lon, lat), altitude, ground, map.sea_level(lon, lat));

                found.retain(|&f| shown.get(f as usize).is_none_or(|&s| s != 0));
                std::iter::once(found.len() as u32).chain(found)
            })
            .collect()
    }

    // The stretches of a track (as `volumesAt` takes it) inside the volumes shown, in the order they start: three
    // numbers each, the feature, the track's first and last points in it
    /// The stretches of a track inside the volumes of a volume layer
    #[wasm_bindgen(js_name = volumeStretches)]
    #[must_use]
    pub fn volume_stretches(&self, id: u32, track: &[f64], shown: &[u8]) -> Vec<u32> {
        let at = self.volumes_at(id, track, shown);
        let mut inside = Vec::new();
        let mut rest = at.as_slice();

        while let [count, more @ ..] = rest {
            let (features, after) = more.split_at((*count as usize).min(more.len()));

            inside.push(features.to_vec());
            rest = after;
        }

        stretches(&inside)
            .iter()
            .flat_map(|s| [s.feature, s.from, s.to])
            .collect()
    }
}
