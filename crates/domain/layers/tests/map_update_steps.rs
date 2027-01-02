//! The steps of a frame (`isard_layers::layered_map::view::MapView::update`), in the order they are drawn: the ground
//! alone, the raster layers grouped by their columns of the canvas, the pages layers draw into, each layer over what is
//! under it. The raster layers' tiles are drawn by the test itself, on a memory without a GPU.

#[path = "common/undrawn.rs"]
mod undrawn;

use isard_graphic_engine::renderer::frame::LayerFrame;
use isard_graphic_engine::renderer::graph::Layering;
use isard_graphic_engine::renderer::ground::{Look, UNIFORM_STRIDE};
use isard_graphic_engine::renderer::ground_pages::{Cut, GroundPages, PageContent};
use isard_layers::layered_map::host::LayersHost;
use isard_layers::layered_map::view::{MapView, Swipe};
use isard_layers::layered_map::view_host::HostFrame;
use isard_layers::xyz::host::FetchFailure;
use isard_layers::xyz::layer::{RasterLayer, RasterOptions, UNCLIPPED};
use isard_layers::xyz::mask::DataMask;
use isard_layers::xyz::native::{Abort, Image, Native, TileLoader, Tiles};
use isard_map::camera::View;
use isard_map::camera::tiles::TileId;
use isard_map::ground::kept::KeptAltitudes;
use isard_map::map::ground_draws::Step;
use isard_map::map::layer::FrameScene;
use isard_map::map::layer::Layer;
use isard_map::map::masks;
use isard_map::map::update::FrameLoading;
use isard_rhi::memory::Numbers;
use isard_system::native::local::{LocalFuture, run_tasks};
use std::rc::Rc;
use undrawn::{CANVAS, Undrawn, map_view};

/// The frames a map is given to load its tiles in
const FRAMES: usize = 8;

/// A layer over the ground: drawn into the ground's pages (a vector style's fills and lines) or into the frame
#[derive(Default)]
struct TestLayer {
    into_pages: bool,
    /// The ground gave it pages to draw into
    given_pages: bool,
}

impl Layer for TestLayer {
    fn update(&mut self, _frame: &LayerFrame<'_, View, KeptAltitudes>, _loading: &FrameLoading<'_>) -> bool {
        false
    }

    fn lists<'a>(&'a self, _scene: &mut FrameScene<'a>, _layering: Layering) {}

    fn page_content(&self, _zoom: f64, _bearing: f64, _relief: bool) -> Option<PageContent> {
        self.into_pages.then(PageContent::default)
    }

    fn take_pages(&mut self, pages: Option<&GroundPages>) {
        self.given_pages = pages.is_some();
    }

    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }
}

/// White tiles, there at once
struct WhiteTiles;

impl Tiles for WhiteTiles {
    fn image(&self, _tile: TileId, size: u32, _abort: &Abort) -> LocalFuture<Result<Image, FetchFailure>> {
        let image = Image::new(size, size, vec![255; (size * size * 4) as usize]).ok_or(FetchFailure::Missing);

        Box::pin(std::future::ready(image))
    }

    fn heights(&self, _tile: TileId, _abort: &Abort) -> LocalFuture<Result<Vec<f32>, FetchFailure>> {
        Box::pin(std::future::ready(Err(FetchFailure::Missing)))
    }
}

type TestMap = MapView<Undrawn, Native>;

/// A map over Paris, without a layer
fn map() -> TestMap {
    map_view(&Numbers::default(), Rc::new(|| {}))
}

/// Adds a raster layer of white tiles, drawn on the `ground` or loaded only for the layers it is draped on; its id
fn add_raster(map: &mut TestMap, ground: bool) -> u32 {
    let options = RasterOptions {
        url: String::new(),
        min_z: 0,
        max_z: 19,
        ground,
        relief: None,
        body: isard_geodesy::body::Body::EARTH,
        size: 256,
        loader: Some(TileLoader(Rc::new(WhiteTiles))),
        grid: None,
        cog: None,
        blank: Rc::from([]),
    };
    let look = Look {
        opacity: 1.0,
        saturation: 1.0,
        clip: UNCLIPPED,
    };

    map.layered.map.layers.add(Box::new(RasterLayer::<Native>::new(
        &Numbers::default(),
        options,
        look,
        Rc::new(|| {}),
    )))
}

fn add_layer(map: &mut TestMap, into_pages: bool) {
    map.layered.map.layers.add(Box::new(TestLayer {
        into_pages,
        ..TestLayer::default()
    }));
}

fn add_relief(map: &mut TestMap) {
    isard_layers::relief::layer::set_terrain(
        &mut map.layered.map,
        &Numbers::default(),
        Some("true"),
        Vec::new(),
        Vec::new(),
        Rc::new(|| {}),
    )
    .unwrap();
}

/// The steps of the map's frame once its tiles are there, in words
fn steps(map: &mut TestMap) -> Vec<String> {
    let mut steps = Vec::new();

    for _ in 0..FRAMES {
        steps = frame(map).0;
        run_tasks();
    }

    steps.into_iter().map(|step| in_words(map, step)).collect()
}

/// One frame: its steps, and whether tiles are still loading
fn frame(map: &mut TestMap) -> (Vec<Step>, bool) {
    let memory = Numbers::default();
    let now = isard_system::platform::now();

    map.layered.map.frame += 1;

    let view = map.layered.map.nav.camera.view();

    map.receive_tiles(now, &LayersHost::new(Rc::new(|| {})));
    map.stream_layers(&view, now, Vec::new());
    map.layered
        .map
        .start_uploads(<Native as isard_layers::xyz::host::RasterHost>::now());
    map.upload_layers(&memory, now);

    let frame = HostFrame {
        view: &view,
        now,
        moving: false,
        canvas: CANVAS,
        effect_ids: false,
        float_targets: false,
    };
    let updated = map.update(&memory, &frame, &[], &mut ());

    (updated.steps, updated.loading)
}

/// What a step draws: "ground" (its depth alone), "raster" (a raster layer's own tiles), "pages" (composed: several
/// raster layers, or what layers draw into them), and in which columns; "layer 1", the second layer of the map
fn in_words(map: &TestMap, step: Step) -> String {
    let map = &map.layered.map;

    match step {
        Step::Layer(index) => {
            let layer = map.layers[index]
                .1
                .as_any()
                .and_then(|layer| layer.downcast_ref::<TestLayer>());

            match layer {
                Some(layer) if layer.given_pages => format!("layer {index} in the pages"),
                Some(_) => format!("layer {index}"),
                None => unreachable!("a raster layer drawn as a layer"),
            }
        }
        Step::Rasters(index) => {
            // The draw's uniforms as the shader reads them: its look (opacity, saturation, columns), its fog, its range
            // (whose last number says its pages are composed)
            let uniforms = map.ground.uniforms();
            let numbers = uniforms[index * UNIFORM_STRIDE as usize..].as_chunks::<4>().0;
            let numbers: Vec<f32> = numbers[..12].iter().map(|&bytes| f32::from_le_bytes(bytes)).collect();
            let (from, to) = (numbers[2], numbers[3]);
            let alone = map.ground.draws()[index].pages.is_none();
            let drawn = match (alone, numbers[11] > 0.0) {
                (true, _) => "ground",
                (false, false) => "raster",
                (false, true) => "pages",
            };

            // The ground alone has no columns
            if alone || [from, to] == UNCLIPPED {
                drawn.to_owned()
            } else {
                format!("{drawn} from {from} to {to}")
            }
        }
    }
}

#[test]
fn an_empty_flat_map_has_no_step() {
    assert_eq!(steps(&mut map()), [""; 0]);
}

#[test]
fn a_relief_alone_is_the_ground() {
    let mut map = map();

    add_relief(&mut map);

    assert_eq!(steps(&mut map), ["ground"]);
}

#[test]
fn raster_layers_under_the_others_are_the_ground() {
    let mut map = map();

    add_relief(&mut map);
    add_raster(&mut map, true);
    add_layer(&mut map, false);

    // Its tiles are asked in the first frame: the ground alone until they are there
    let (first, loading) = frame(&mut map);

    assert!(loading);
    assert_eq!(
        first.iter().map(|&s| in_words(&map, s)).collect::<Vec<_>>(),
        ["ground", "layer 1"]
    );

    run_tasks();
    assert_eq!(steps(&mut map), ["raster", "layer 1"]);

    // Two of them: one draw
    let mut map = self::map();

    add_raster(&mut map, true);
    add_raster(&mut map, true);

    assert_eq!(steps(&mut map), ["pages"]);
}

#[test]
fn a_raster_layer_off_the_ground_is_not_drawn() {
    let mut map = map();

    add_raster(&mut map, false);
    add_layer(&mut map, false);

    assert_eq!(steps(&mut map), ["layer 1"]);

    // The relief under it is still the ground
    add_relief(&mut map);

    assert_eq!(steps(&mut map), ["ground", "layer 1"]);
}

#[test]
fn a_raster_layer_is_still_cut_by_another_that_is_hidden() {
    let mut map = map();
    let mask = add_raster(&mut map, true);
    let cut = add_raster(&mut map, true);
    let by_tiles = Cut {
        outside: false,
        altitudes: None,
    };

    map.layered
        .map
        .layers
        .layer_of_mut::<RasterLayer<Native>>(cut)
        .unwrap()
        .set_data_mask(Some(DataMask {
            by: mask,
            cut: by_tiles,
        }));
    map.layered.map.layers.set_visible(mask, false);

    // Only the raster layer cut is drawn, and it is
    assert_eq!(steps(&mut map), ["pages"]);

    let raster = |id| masks::raster(&map.layered.map.layers, id).unwrap();

    assert!(raster(mask).pool().loaded().next().is_some(), "the mask's tiles loaded");
    assert!(
        !raster(cut).mask_changed(raster(mask).pool()),
        "read by the layer it cuts"
    );
}

#[test]
fn a_hidden_raster_layer_that_masks_nothing_loads_nothing() {
    let mut map = map();
    let hidden = add_raster(&mut map, true);

    map.layered.map.layers.set_visible(hidden, false);
    assert_eq!(steps(&mut map), [""; 0]);
    assert!(
        masks::raster(&map.layered.map.layers, hidden)
            .unwrap()
            .pool()
            .loaded()
            .next()
            .is_none()
    );
}

#[test]
fn a_vector_style_draws_into_the_pages_of_the_raster_layers_under_it() {
    let mut map = map();

    add_raster(&mut map, true);
    add_layer(&mut map, true);
    add_layer(&mut map, true);

    assert_eq!(
        steps(&mut map),
        ["pages", "layer 1 in the pages", "layer 2 in the pages"]
    );
}

#[test]
fn a_vector_style_alone_draws_into_the_pages_of_the_ground() {
    let mut map = map();

    add_layer(&mut map, true);

    assert_eq!(steps(&mut map), ["pages", "layer 0 in the pages"]);
}

#[test]
fn a_layer_in_the_frame_between_two_of_a_vector_style_parts_their_pages() {
    let mut map = map();

    add_layer(&mut map, true);
    add_layer(&mut map, false);
    add_layer(&mut map, true);

    assert_eq!(
        steps(&mut map),
        [
            "pages",
            "layer 0 in the pages",
            "layer 1",
            "pages",
            "layer 2 in the pages"
        ]
    );
}

#[test]
fn each_side_of_a_swipe_is_a_draw_of_the_ground() {
    let mut map = map();
    let left = add_raster(&mut map, true);
    let right = add_raster(&mut map, true);

    map.swipe = Some(Swipe {
        x: 300.0,
        right: false,
        layers: vec![left],
        others: vec![right],
    });

    assert_eq!(
        steps(&mut map),
        ["raster from -1000000000 to 300", "raster from 300 to 1000000000"]
    );
}

#[test]
fn a_layer_between_two_raster_layers_parts_their_draws() {
    let mut map = map();

    add_raster(&mut map, true);
    add_layer(&mut map, false);
    add_raster(&mut map, true);

    assert_eq!(steps(&mut map), ["raster", "layer 1", "raster"]);
}
