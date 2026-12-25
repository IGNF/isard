//! A source's blank tiles (`raster::blank`) on recorded answers of the Géoplateforme's orthophotos
//! (`ORTHOIMAGERY.ORTHOPHOTOS`, `PM`, JPEG) near Mont Blanc, where the orthophotos end at the Italian border

use isard_layers::xyz::blank::Blank;
use isard_layers::xyz::blank::is_blank;
use isard_system::edges;
use std::rc::Rc;

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../tests/fixtures/geoplateforme");

const ORTHO: &str = "https://data.geopf.fr/wmts?SERVICE=WMTS&REQUEST=GetTile&TILEMATRIX={z}\
&LAYER=ORTHOIMAGERY.ORTHOPHOTOS&FORMAT=image/jpeg";

fn read(name: &str) -> Vec<u8> {
    std::fs::read(format!("{FIXTURES}/{name}")).unwrap()
}

/// Decoded to RGBA8, as the native application's decoder does, its four edges (what the browser's decoding worker
/// reads too) and its side
fn pixels(name: &str) -> (Vec<u8>, usize) {
    let image = image::load_from_memory(&read(name)).unwrap().into_rgba8();
    let side = image.width() as usize;

    (edges(image.as_raw(), side), side)
}

#[test]
fn a_whole_blank_tile_is_recognized_from_its_bytes() {
    let blank = Blank::of(ORTHO, &Rc::from([]));

    // Level 14 on the Italian side: the white JPEG
    assert!(is_blank(&read("ortho-14-8509-5842-blank.jpg"), &blank.tiles));
    assert!(!is_blank(&read("ortho-14-8502-5845-border.jpg"), &blank.tiles));
}

#[test]
fn a_tile_the_border_crosses_is_partly_blank() {
    let blank = Blank::of(ORTHO, &Rc::from([]));
    let (border, side) = pixels("ortho-14-8502-5845-border.jpg");
    let (snow, _) = pixels("ortho-14-8506-5838-snow.jpg");

    assert!(blank.padded(14, &border, side));
    // A glacier, white in places to the last bit, is not
    assert!(!blank.padded(14, &snow, side));
    // Under level 13, the world's imagery: never padded
    assert!(!blank.padded(12, &border, side));
}

#[test]
fn other_sources_keep_their_own_list_and_no_pixel_rule() {
    let given: Rc<[(u32, u64)]> = Rc::from([(10, 1)]);
    let other = Blank::of("https://tiles.example.org/{z}/{x}/{y}.jpg", &given);
    let plan = Blank::of(
        "https://data.geopf.fr/wmts?SERVICE=WMTS&LAYER=GEOGRAPHICALGRIDSYSTEMS.PLANIGNV2&FORMAT=image/png",
        &given,
    );
    let (border, side) = pixels("ortho-14-8502-5845-border.jpg");

    assert_eq!(&*other.tiles, &[(10, 1)]);
    assert!(!other.padded(14, &border, side));
    // PLAN IGN's white (glaciers, roads) is its drawing: its blank PNG only, with the page's
    assert_eq!(plan.tiles.len(), 3);
    assert!(!plan.padded(14, &border, side));
}
