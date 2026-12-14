//! Domain · lidar — a point cloud's colors apart from its points; does not know how they are drawn. The default class
//! of each ASPRS and `LiDAR HD` code, the default ramp of the altitudes, the textures the engines draw them from (256
//! RGBA texels each), and the range of the intensities read from the first points. The native engine's defaults, and
//! the browser's before the page sets its style; the page's `CLASSIFICATIONS` and `ELEVATION_RAMP` say the same (a test
//! reads them)

use isard_graphic_engine::renderer::feature_tables::RAMP_TEXELS;
use isard_graphic_engine::renderer::meshes::vertices::points::{INTENSITY, STRIDE};

/// How a class is drawn: its color, and whether it is
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Class {
    /// RGB
    pub color: [u8; 3],
    /// Drawn, else hidden
    pub visible: bool,
}

/// What an application changes of a class: its color, its visibility, either left as the default when none
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClassStyle {
    /// RGB
    pub color: Option<[u8; 3]>,
    /// Drawn, else hidden
    pub visible: Option<bool>,
}

/// A class not listed (`CLASSIFICATIONS`): light grey, drawn
pub const UNLISTED: Class = Class {
    color: [0xc8, 0xc8, 0xc8],
    visible: true,
};

/// Shorthand for the table
const fn class(rgb: u32, visible: bool) -> Class {
    Class {
        color: [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8],
        visible,
    }
}

/// The default classes: ASPRS LAS 1.4, then IGN's `LiDAR HD` (64 permanent structures, 65 artefacts, 66 virtual points,
/// 67 miscellaneous buildings); the noise (7, 18) and the artefacts hidden
pub const CLASSIFICATIONS: [(u8, Class); 23] = [
    (0, class(0xa6_a6a6, true)),
    (1, class(0xc8_c8c8, true)),
    (2, class(0xb0_8458, true)),
    (3, class(0x9c_cc65, true)),
    (4, class(0x5a_a83f, true)),
    (5, class(0x2e_7d32, true)),
    (6, class(0xe5_7352, true)),
    (7, class(0xff_00ff, false)),
    (8, class(0xff_0000, true)),
    (9, class(0x3d_8fd6, true)),
    (10, class(0x8e_6bb0, true)),
    (11, class(0x7a_7a7a, true)),
    (12, class(0xff_e680, true)),
    (13, class(0xff_ff00, true)),
    (14, class(0xff_c800, true)),
    (15, class(0xc8_9600, true)),
    (16, class(0xff_9632, true)),
    (17, class(0xb4_8cc8, true)),
    (18, class(0xff_00ff, false)),
    (64, class(0x8c_6e5a, true)),
    (65, class(0xff_00ff, false)),
    (66, class(0x5a_6ec8, true)),
    (67, class(0xe6_966e, true)),
];

/// The default ramp of the altitudes, low to high: a value and its RGBA
pub const ELEVATION_RAMP: [(f64, [u8; 4]); 5] = [
    (0.0, [0x2b, 0x83, 0xba, 0xff]),
    (0.25, [0xab, 0xdd, 0xa4, 0xff]),
    (0.5, [0xff, 0xff, 0xbf, 0xff]),
    (0.75, [0xfd, 0xae, 0x61, 0xff]),
    (1.0, [0xd7, 0x19, 0x1c, 0xff]),
];

/// The default class of a code
#[must_use]
pub fn default_class(code: u8) -> Class {
    CLASSIFICATIONS
        .iter()
        .find(|(c, _)| *c == code)
        .map_or(UNLISTED, |(_, class)| *class)
}

/// The colors of the 256 classes (RGBA, alpha 0 hides one): the defaults, `overrides` over them
#[must_use]
pub fn palette(overrides: &[(u8, ClassStyle)]) -> Vec<u8> {
    (0..=255u8)
        .flat_map(|code| {
            let base = default_class(code);
            let own = overrides
                .iter()
                .rev()
                .find(|(c, _)| *c == code)
                .map(|(_, own)| *own)
                .unwrap_or_default();
            let [r, g, b] = own.color.unwrap_or(base.color);

            [r, g, b, if own.visible.unwrap_or(base.visible) { 255 } else { 0 }]
        })
        .collect()
}

/// A ramp of byte colors as 256 RGBA texels from its lowest value to its highest, each stop's color reached at its
/// value and interpolated between (`isard_data::style::ramp_texels`, the page's `rampTexels`)
#[must_use]
pub fn ramp_texels(ramp: &[(f64, [u8; 4])]) -> Vec<u8> {
    let stops: Vec<(f64, [f64; 4])> = ramp
        .iter()
        .map(|&(value, rgba)| (value, rgba.map(|c| f64::from(c) / 255.0)))
        .collect();

    isard_data::style::ramp_texels(&stops, RAMP_TEXELS)
}

/// The 2nd and 98th percentiles of the intensities of vertices (to 16 units): the range the intensities are mapped on
#[must_use]
pub fn intensity_range(vertices: &[u8]) -> Option<[f64; 2]> {
    let mut histogram = vec![0u32; 4096];
    let mut count = 0u32;

    for v in vertices.as_chunks::<STRIDE>().0 {
        histogram[usize::from(u16::from_le_bytes([v[INTENSITY], v[INTENSITY + 1]]) >> 4)] += 1;
        count += 1;
    }
    if count == 0 {
        return None;
    }

    let at = |q: f64| {
        let target = (f64::from(count - 1) * q).round() as u32;
        let mut seen = 0;
        let bin = histogram.iter().position(|&n| {
            seen += n;

            seen > target
        });

        f64::from(bin.unwrap_or(0) as u32 * 16)
    };
    let (lo, hi) = (at(0.02), at(0.98));

    Some([lo, if hi > lo { hi } else { lo + 16.0 }])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_palette_its_overrides_over_the_defaults() {
        let p = palette(&[
            (
                2,
                ClassStyle {
                    color: Some([255, 0, 0]),
                    visible: None,
                },
            ),
            (
                6,
                ClassStyle {
                    color: None,
                    visible: Some(false),
                },
            ),
        ]);

        assert_eq!(&p[8..12], &[255, 0, 0, 255]);
        assert_eq!(&p[24..28], &[0xe5, 0x73, 0x52, 0]);
        assert_eq!(&p[7 * 4 + 3], &0, "the noise hidden");
        assert_eq!(&p[200 * 4..200 * 4 + 4], &[0xc8, 0xc8, 0xc8, 255]);
    }

    #[test]
    fn a_ramp_from_its_lowest_stop_to_its_highest() {
        let texels = ramp_texels(&ELEVATION_RAMP);

        assert_eq!(texels.len(), 1024);
        assert_eq!(&texels[..4], &[0x2b, 0x83, 0xba, 0xff]);
        assert_eq!(&texels[1020..], &[0xd7, 0x19, 0x1c, 0xff]);
        assert_eq!(ramp_texels(&[(5.0, [10, 20, 30, 255])])[..4], [10, 20, 30, 255]);
    }

    #[test]
    fn intensities_range_over_their_bulk() {
        let mut v = Vec::new();

        for i in 0..1000u16 {
            let mut vertex = [0u8; STRIDE];

            vertex[INTENSITY..INTENSITY + 2].copy_from_slice(&(if i == 999 { 60_000 } else { i }).to_le_bytes());
            v.extend(vertex);
        }

        let [lo, hi] = intensity_range(&v).unwrap();

        assert!((lo - 16.0).abs() < 1.0 && (hi - 976.0).abs() < 1.0, "{lo} {hi}");
        assert_eq!(intensity_range(&[]), None);
        assert_eq!(intensity_range(&[0; STRIDE]), Some([0.0, 16.0]));
    }
}
