//! A raster layer cut by a vector tile layer's polygons (`isard_map::map::masks`): the pages of the mask the map
//! draws in a frame, on a memory without a GPU. Here because the raster layer and the vector layer are this crate's.

#[path = "common/undrawn.rs"]
mod undrawn;

use isard_data::style::layer::{Kind, LayerRule};
use isard_graphic_engine::renderer::ground::Look;
use isard_graphic_engine::renderer::ground_pages::Cut;
use isard_graphic_engine::renderer::overlay::DrapeStyle;
use isard_graphic_engine::renderer::pages::Tile;
use isard_layers::layered_map::host::LayersHost;
use isard_layers::layered_map::view::MapView;
use isard_layers::layered_map::view_host::{HostFrame, OwnLayers, OwnUpdate};
use isard_layers::vector_tiles::drawn::VectorLayer;
use isard_layers::vector_tiles::loading::StreamAt;
use isard_layers::vector_tiles::source::VectorTileSource;
use isard_layers::xyz::layer::{RasterLayer, RasterOptions, UNCLIPPED};
use isard_layers::xyz::mask::DataMask;
use isard_layers::xyz::native::Native;
use isard_map::map::failures::LayerFailures;
use isard_map::map::ground_draws::Step;
use isard_map::map::layer::Layer;
use isard_rhi::memory::Numbers;
use std::rc::Rc;
use undrawn::{CANVAS, Undrawn, map_view};

type TestMap = MapView<Undrawn, Native>;

/// A host that prepares nothing, and keeps the tiles of the raster draped on each layer
#[derive(Default)]
struct Host(Vec<Vec<Tile>>);

impl OwnLayers<Native> for Host {
    fn update(&mut self, _: &mut dyn Layer, own: &OwnUpdate<'_, Native>) -> Option<bool> {
        let drape = own.frame.drape;

        self.0
            .extend(drape.map(|pages| sorted(pages.pool.loaded().map(|(tile, _)| tile))));

        Some(false)
    }
}

fn sorted(tiles: impl IntoIterator<Item = Tile>) -> Vec<Tile> {
    let mut tiles: Vec<Tile> = tiles.into_iter().collect();

    tiles.sort_unstable();

    tiles
}

/// A map of a raster layer cut by a vector tile layer's polygons: it, the raster layer's id and the vector one's
fn cut_raster(gpu: &Numbers, ground: bool) -> (TestMap, u32, u32) {
    let mut map = map_view(gpu, Rc::new(|| {}));
    let layered = &mut map.layered;
    let mut vector = VectorLayer::new(gpu);

    vector.set_rules(vec![LayerRule::new(Kind::Fill)]);

    let mask = layered.map.layers.add(Box::new(vector));

    layered.vector_tiles.add(mask, LayerFailures::default());
    let options = RasterOptions {
        url: "https://tiles.test/{z}/{x}/{y}.png".into(),
        min_z: 0,
        max_z: 19,
        ground,
        relief: None,
        body: isard_geodesy::body::Body::EARTH,
        size: 256,
        loader: None,
        grid: None,
        cog: None,
        blank: Rc::from([]),
    };
    let look = Look {
        opacity: 1.0,
        saturation: 1.0,
        clip: UNCLIPPED,
    };
    let mut raster = RasterLayer::<Native>::new(gpu, options, look, Rc::new(|| {}));

    raster.set_data_mask(Some(DataMask {
        by: mask,
        cut: Cut {
            outside: false,
            altitudes: None,
        },
    }));

    let raster = layered.map.layers.add(Box::new(raster));

    layered
        .vector_tiles
        .set_source(&mut layered.map.layers, mask, VectorTileSource::new(14), f64::INFINITY);

    (map, raster, mask)
}

/// The next frame of `map`, seen from `center`: the tiles its mask has a page of. `answered`: the source of the
/// vector tiles said of each it wants that it has none
fn frame(map_view: &mut TestMap, gpu: &Numbers, center: (f64, f64), mask: u32, answered: bool) -> (Vec<Tile>, Host) {
    let layered = &mut map_view.layered;
    let map = &mut layered.map;

    map.nav.camera.set_view(center.0, center.1, 12.0, 0.0, 0.0);

    let view = map.nav.camera.view();
    let mut host = Host::default();

    map.frame += 1;
    layered.vector_tiles.stream(
        &mut map.layers,
        (&view, &map.nav.relief_tops),
        StreamAt {
            frame: map.frame,
            moving: false,
            now: 0.0,
        },
    );
    if answered {
        let layer = map.layers.layer_of_mut::<VectorLayer>(mask).expect("the vector layer");

        for node in layer.streaming.wanted().to_vec() {
            layer.streaming.missing(node);
        }
    }

    map_view.receive_tiles(0.0, &LayersHost::new(Rc::new(|| {})));
    map_view.stream_layers(&view, 0.0, Vec::new());
    map_view.layered.map.uploads_until = f64::INFINITY;
    map_view.upload_layers(gpu, 0.0);

    let frame = HostFrame {
        view: &view,
        now: 0.0,
        moving: false,
        canvas: CANVAS,
        effect_ids: false,
        float_targets: false,
    };
    let updated = map_view.update(gpu, &frame, &[], &mut host);
    let Some(Step::Rasters(draw)) = updated.steps.first() else {
        return (Vec::new(), host);
    };
    let pages = map_view.layered.map.ground.pages(*draw).expect("the mask's pages");

    (sorted(pages.composed().map(|(tile, _)| tile)), host)
}

fn tiles_of(map: &TestMap, raster: u32) -> Vec<Tile> {
    let source = isard_map::map::masks::raster(&map.layered.map.layers, raster).expect("the raster layer");

    sorted(source.tiles().iter().copied())
}

#[test]
fn a_mask_has_the_pages_of_a_view_in_the_view_s_own_frame() {
    let gpu = Numbers::default();
    let (mut map, raster, mask) = cut_raster(&gpu, true);

    for center in [(-2.03, 48.63), (2.35, 48.85)] {
        let (pages, _) = frame(&mut map, &gpu, center, mask, true);

        assert_ne!(pages, []);
        assert_eq!(pages, tiles_of(&map, raster));
    }
}

#[test]
fn a_mask_has_no_page_where_a_vector_tile_is_still_to_come() {
    let gpu = Numbers::default();
    let (mut map, raster, mask) = cut_raster(&gpu, true);
    let center = (-2.03, 48.63);

    let (pages, _) = frame(&mut map, &gpu, center, mask, false);

    assert_eq!(pages, Vec::<Tile>::new());

    let (pages, _) = frame(&mut map, &gpu, center, mask, true);

    assert_eq!(pages, tiles_of(&map, raster));
}

/// The tiles vector tile layer `id` asks for
fn asked(map: &TestMap, id: u32) -> Vec<u64> {
    let streaming = &map
        .layered
        .map
        .layers
        .layer_of::<VectorLayer>(id)
        .expect("the vector layer")
        .streaming;

    streaming
        .wanted()
        .iter()
        .map(|&node| streaming.tree().key(node))
        .collect()
}

#[test]
fn hidden_vector_tiles_ask_for_nothing_as_the_camera_moves_unless_they_mask_a_shown_layer() {
    let gpu = Numbers::default();
    let (mut map, raster, mask) = cut_raster(&gpu, true);
    let [here, there, further] = [(-2.03, 48.63), (2.35, 48.85), (7.75, 48.58)];

    frame(&mut map, &gpu, here, mask, false);

    let first = asked(&map, mask);

    map.layered.map.layers.set_group_visible(mask, false);
    frame(&mut map, &gpu, there, mask, false);

    let masking = asked(&map, mask);

    assert_ne!(masking, first, "the raster layer it cuts is shown");

    map.layered.map.layers.set_visible(raster, false);
    frame(&mut map, &gpu, further, mask, false);
    assert_eq!(asked(&map, mask), masking);
    assert!(!map.layered.vector_tiles.needs_update(&map.layered.map.layers));
}

#[test]
fn a_raster_off_the_ground_is_cut_where_it_is_draped() {
    let gpu = Numbers::default();
    let (mut map, raster, mask) = cut_raster(&gpu, false);
    let center = (-2.03, 48.63);

    // Draped on nothing: no page of its mask asked for
    assert_eq!(frame(&mut map, &gpu, center, mask, true).0, Vec::<Tile>::new());

    let mut draped = VectorLayer::new(&gpu);

    draped.drape = Some(DrapeStyle {
        raster,
        all_faces: false,
        opacity: 1.0,
    });
    map.layered.map.layers.add(Box::new(draped));

    let (pages, host) = frame(&mut map, &gpu, center, mask, true);

    assert_eq!(pages, tiles_of(&map, raster));
    assert_eq!(host.0.len(), 1, "one layer is given the raster draped on it");
}

#[test]
fn a_hidden_raster_is_no_longer_draped_on_the_3d_layers() {
    let gpu = Numbers::default();
    let (mut map, raster, mask) = cut_raster(&gpu, true);
    let mut draped = VectorLayer::new(&gpu);

    draped.drape = Some(DrapeStyle {
        raster,
        all_faces: false,
        opacity: 1.0,
    });
    map.layered.map.layers.add(Box::new(draped));

    let layers_given = |map: &mut TestMap| frame(map, &gpu, (-2.03, 48.63), mask, true).1.0.len();

    assert_eq!(layers_given(&mut map), 1);
    map.layered.map.layers.set_visible(raster, false);
    assert_eq!(layers_given(&mut map), 0);
}
