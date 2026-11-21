//! A point cloud's colors apart from its points: the default class of each ASPRS and `LiDAR HD` code, the default ramp
//! of the altitudes, and the textures the engines draw them from (256 RGBA texels each). The native engine's defaults,
//! and the browser's before the page sets its style; the page's `CLASSIFICATIONS` and `ELEVATION_RAMP` say the same
//! (a test reads them)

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

/// A ramp as 256 RGBA texels from its lowest value to its highest, each stop's color reached at its value and
/// interpolated between (the page's `rampTexels`)
#[must_use]
pub fn ramp_texels(ramp: &[(f64, [u8; 4])]) -> Vec<u8> {
    let mut stops = ramp.to_vec();

    stops.sort_by(|a, b| a.0.total_cmp(&b.0));

    let min = stops.first().map_or(0.0, |s| s.0);
    let max = stops.last().map_or(1.0, |s| s.0);

    (0..256)
        .flat_map(|i| {
            let v = min + (max - min) * f64::from(i) / 255.0;
            let k = stops.iter().skip(1).take_while(|s| s.0 < v).count();
            let (v0, c0) = stops.get(k).copied().unwrap_or((min, [0, 0, 0, 255]));
            let (v1, c1) = stops.get(k + 1).copied().unwrap_or((v0, c0));
            let t = if v1 > v0 {
                ((v - v0) / (v1 - v0)).clamp(0.0, 1.0)
            } else {
                0.0
            };

            std::array::from_fn::<u8, 4, _>(|j| {
                let (a, b) = (f64::from(c0[j]) / 255.0, f64::from(c1[j]) / 255.0);

                ((a + (b - a) * t) * 255.0).round() as u8
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The page's source of the tables (`packages/typescript/src/lidar/pointclouds.ts`)
    const PAGE: &str = include_str!("../../../packages/typescript/src/lidar/pointclouds.ts");

    /// The page's table named `name`, its source
    fn page_table(name: &str) -> &'static str {
        let from = PAGE.find(&format!("export const {name}")).expect("the page's table");
        let end = |close: &str| PAGE[from..].find(close).unwrap_or(PAGE.len());

        &PAGE[from..from + end("};").min(end("];"))]
    }

    /// The `#rrggbb` colors of the page's table named `name`, in order
    fn page_colors(name: &str) -> Vec<String> {
        page_table(name)
            .split('\'')
            .filter(|part| part.starts_with('#') && part.len() == 7)
            .map(str::to_owned)
            .collect()
    }

    /// `#rrggbb`
    fn hex([r, g, b]: [u8; 3]) -> String {
        format!("#{r:02x}{g:02x}{b:02x}")
    }

    #[test]
    fn the_pages_tables_are_these() {
        let classes: Vec<String> = CLASSIFICATIONS.iter().map(|(_, c)| hex(c.color)).collect();
        let ramp: Vec<String> = ELEVATION_RAMP.iter().map(|(_, c)| hex([c[0], c[1], c[2]])).collect();

        assert_eq!(page_colors("CLASSIFICATIONS"), classes);
        assert_eq!(page_colors("ELEVATION_RAMP"), ramp);

        let hidden = page_table("CLASSIFICATIONS").matches("visible: false").count();

        assert_eq!(hidden, CLASSIFICATIONS.iter().filter(|(_, c)| !c.visible).count());
    }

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
}
