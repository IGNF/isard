//! A NITF image's outer corners (`isard_layers::xyz::nitf::Corners`) against those GDAL reads in the files of
//! `tests/fixtures/nitf/` (`scripts/test/nitf-fixture.py`): the `IGEOLO` corners, centers of the corner pixels, carried
//! half a pixel out.

use isard_graphic_engine::formats::nitf::File;
use isard_layers::xyz::nitf::Corners;

#[test]
fn outer_corners_are_those_gdal_reads() {
    let directory = format!("{}/../../../tests/fixtures/nitf", env!("CARGO_MANIFEST_DIR"));
    let read = |name: &str| std::fs::read(format!("{directory}/{name}")).expect("a file of the NITF fixture");
    let reference: serde_json::Value = serde_json::from_slice(&read("nitf.json")).expect("the fixture is JSON");
    let tolerance = reference["cornerTolerance"].as_f64().expect("a tolerance");
    let cases = reference["cases"].as_array().expect("the fixture's cases");

    // The example's frame excepted: GDAL does not read its coverage section
    for case in cases.iter().filter(|case| !case["corners"].is_null()) {
        let file = case["file"].as_str().expect("a file's name");
        let image = &File::parse(&read(file)).expect("a NITF file").images[0];
        let image = image.as_ref().expect("a compression read");
        let corners = Corners::of_image(image).expect("an image with corners").0;

        for (i, corner) in corners.iter().enumerate() {
            for (axis, found) in corner.iter().enumerate() {
                let expected = case["corners"][i][axis].as_f64().expect("a coordinate");

                assert!(
                    (found - expected).abs() <= tolerance,
                    "{file}: corner {i}: {found}, GDAL reads {expected}"
                );
            }
        }
    }
}
