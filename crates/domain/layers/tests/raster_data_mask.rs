//! Where a raster layer cut by another's altitudes is kept (`RasterMask`'s `raster` and `range`), against what the
//! TypeScript implementation of the masks kept before the engine drew them (`tests/fixtures/raster-data-mask.json`,
//! recorded from its `decodeHeights` and its test of the range): a pixel's altitude from its encoding's weights
//! (`relief::encodings::Encoding::weights`) in 32-bit floats, as `compose_page.wgsl` sums it. The sum and the comparison
//! with the range are written again here: the weights alone are tested. The shader itself is by the images of
//! `apps/native/tests/wgpu.rs` (`raster_data_mask`, `masked_raster_layer_over_relief`).
//!
//! Tolerance: a pixel whose altitude is within a centimetre of a bound of the range is not compared in Terrain-RGB.
//! Its tenths of a metre are not exact in floats, the old code and the GPU do not round them alike, and the encoding
//! itself is to the decimetre. Terrarium's altitudes are exact in 32 bits: every pixel compared.

use isard_layers::relief::encodings::Encoding;
use serde_json::Value;

#[test]
fn the_weights_of_an_encoding_give_the_altitudes_the_typescript_masks_compared() {
    let path = format!(
        "{}/../../../tests/fixtures/raster-data-mask.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let fixture: Value = serde_json::from_str(&std::fs::read_to_string(&path).expect("the fixture")).expect("JSON");
    let numbers = |value: &Value| -> Vec<f64> {
        let list = value.as_array().expect("a list");

        list.iter().map(|n| n.as_f64().expect("a number")).collect()
    };
    let mut compared = 0;

    for case in fixture["cases"].as_array().expect("cases") {
        let encoding = match case["encoding"].as_str() {
            Some("terrarium") => Encoding::Terrarium,
            Some("mapbox") => Encoding::Mapbox,
            other => panic!("an encoding: {other:?}"),
        };
        let [red, green, blue, constant] = encoding.weights().map(|weight| weight as f32);
        let range = numbers(&case["range"]);
        let (min, max) = (range[0] as f32, range[1] as f32);
        let pixels = case["pixels"].as_array().expect("pixels");

        for (pixel, within) in pixels.iter().zip(numbers(&case["within"])) {
            let rgba = numbers(pixel);
            let altitude = rgba[0] as f32 * red + rgba[1] as f32 * green + rgba[2] as f32 * blue + constant;
            let near_a_bound = (altitude - min).abs() < 0.01 || (altitude - max).abs() < 0.01;

            if encoding == Encoding::Mapbox && near_a_bound {
                continue;
            }
            assert_eq!(
                altitude >= min && altitude <= max,
                within > 0.5,
                "{encoding:?} {rgba:?} ({altitude} m) in {min}..{max}"
            );
            compared += 1;
        }
    }

    // 2 encodings, 5 ranges, 15 pixels: 150, less Terrain-RGB's at a bound
    assert!(compared >= 140, "{compared} pixels compared");
}
