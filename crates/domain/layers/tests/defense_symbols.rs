//! The military symbols against `tests/fixtures/military-symbols.json` and `.png`: what milsymbol draws for a few
//! hundred symbol codes (MIL-STD-2525C's letters, MIL-STD-2525D's digits), its SVG rasterized by Chrome
//! (`scripts/test/military-symbols-fixture.ts`). Same size and anchor exactly; the pixels within a tolerance, since
//! two rasterizers do not blend an edge alike and the letters are Arimo's where Chrome writes Arial's.

use isard_layers::defense::symbols;
use serde::Deserialize;

#[derive(Deserialize)]
struct Case {
    sidc: String,
    /// Whether isard draws it; the others are recorded as not drawn yet
    drawn: bool,
    #[serde(default)]
    x: u32,
    #[serde(default)]
    y: u32,
    #[serde(default)]
    width: u32,
    #[serde(default)]
    height: u32,
    #[serde(default)]
    anchor: [f64; 2],
}

#[derive(Deserialize)]
struct Fixture {
    size: f64,
    cases: Vec<Case>,
}

/// The mean difference of a symbol's pixels allowed, over its four channels premultiplied, out of 255. Measured on
/// the recorded codes at their size of 40: 1.5 on average and 5.2 at worst, the worst being the icons that are
/// words (`BPAD`, `GRAY`), whose letters are Arimo's for Arial's and sit a third of a pixel lower than Chrome's
/// (3.5 would let 470 of the 487 through). The size and the anchor, compared exactly, are what show a part missing
/// or a wrong frame; this tolerance shows a symbol drawn otherwise, not a thin line missing in an icon
const MEAN_TOLERANCE: f64 = 6.0;

/// The share of a symbol's pixels allowed to differ by more than a quarter of the range (64 of 255) in a channel:
/// 4.6 % at worst on the recorded codes, the same words' outlines
const FAR_TOLERANCE: f64 = 0.055;

/// A pixel with its color multiplied by its opacity, as the two images are compared: a transparent pixel has no
/// color to differ by
fn premultiplied(pixel: [u8; 4]) -> [f64; 4] {
    let alpha = f64::from(pixel[3]) / 255.0;

    [
        f64::from(pixel[0]) * alpha,
        f64::from(pixel[1]) * alpha,
        f64::from(pixel[2]) * alpha,
        f64::from(pixel[3]),
    ]
}

/// The reference image: its width and its pixels (red, green, blue, opacity)
fn reference() -> (u32, Vec<u8>) {
    let decoder = png::Decoder::new(std::io::Cursor::new(
        &include_bytes!("../../../../tests/fixtures/military-symbols.png")[..],
    ));
    let mut reader = decoder.read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();

    assert_eq!(info.color_type, png::ColorType::Rgba);

    (info.width, pixels)
}

#[test]
fn the_symbols_are_milsymbols_within_the_tolerance() {
    let fixture: Fixture =
        serde_json::from_str(include_str!("../../../../tests/fixtures/military-symbols.json")).unwrap();
    let (atlas_width, atlas) = reference();
    let (mut alike, mut differ, mut not_drawn) = (0, Vec::new(), 0);
    let (mut worst_mean, mut worst_far) = (0.0_f64, 0.0_f64);

    for case in &fixture.cases {
        let ours = symbols::image(&case.sidc, fixture.size);

        if !case.drawn {
            assert!(ours.is_none(), "{}: recorded as not drawn", case.sidc);
            not_drawn += 1;
            continue;
        }

        let ours = ours.unwrap_or_else(|| panic!("{}: not drawn", case.sidc));

        assert_eq!(
            (ours.width, ours.height),
            (case.width, case.height),
            "{}: its size",
            case.sidc
        );
        for (ours, recorded) in ours.anchor.iter().zip(case.anchor) {
            assert!((ours - recorded).abs() < 1e-9, "{}: its anchor", case.sidc);
        }

        let (mut sum, mut far) = (0.0, 0);

        for row in 0..case.height {
            let from = (((case.y + row) * atlas_width + case.x) * 4) as usize;
            let recorded = &atlas[from..from + (case.width * 4) as usize];
            let drawn = &ours.rgba[(row * case.width * 4) as usize..((row + 1) * case.width * 4) as usize];

            for (ours, recorded) in drawn.as_chunks::<4>().0.iter().zip(recorded.as_chunks::<4>().0) {
                let (ours, recorded) = (premultiplied(*ours), premultiplied(*recorded));
                let differences = [0, 1, 2, 3].map(|channel| (ours[channel] - recorded[channel]).abs());

                sum += differences.iter().sum::<f64>() / 4.0;
                far += usize::from(differences.iter().any(|difference| *difference > 64.0));
            }
        }

        let pixels = f64::from(case.width * case.height);
        let (mean, far) = (sum / pixels, far as f64 / pixels);

        worst_mean = worst_mean.max(mean);
        worst_far = worst_far.max(far);
        if mean > MEAN_TOLERANCE || far > FAR_TOLERANCE {
            differ.push(format!("{} (mean {mean:.2}, far {:.1} %)", case.sidc, far * 100.0));
        } else {
            alike += 1;
        }
    }

    println!(
        "{alike} alike, {} differ, {not_drawn} not drawn; worst mean {worst_mean:.2}, worst far {:.1} %",
        differ.len(),
        worst_far * 100.0
    );
    assert!(differ.is_empty(), "beyond the tolerance: {differ:#?}");
}
