//! Fields from an image, as wind maps ship them (PNG): the east component in red, the north in green, each scaled from
//! 0-255 to its range, none where the image is less than half opaque; several fields one under the other (a model's
//! hours).

use super::wind::FlowField;

/// How an image holds its fields: where its pixels are, the range of each component, how many fields one under the
/// other (the first at the top)
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(isard_api, api(interface))]
pub struct ImageFields {
    /// The longitudes and latitudes of the corner pixels: west, south, east, north (degrees)
    #[cfg_attr(isard_api, api(ts = "[west: number, south: number, east: number, north: number]"))]
    pub bounds: [f64; 4],
    /// The east component's range (m/s), red 0 to 255
    #[cfg_attr(isard_api, api(ts = "[min: number, max: number]"))]
    pub u: [f64; 2],
    /// The north component's range (m/s), green 0 to 255
    #[cfg_attr(isard_api, api(ts = "[min: number, max: number]"))]
    pub v: [f64; 2],
    /// Fields one under the other (1 by default)
    #[cfg_attr(isard_api, api(ts = "number"))]
    pub count: Option<usize>,
}

/// The fields of an image's `rgba` pixels (`width` wide, row after row), read as `fields` says
#[must_use]
pub fn fields_from_pixels(rgba: &[u8], width: usize, fields: &ImageFields) -> Vec<FlowField> {
    let height = rgba.len() / 4 / width.max(1);
    // At most a field a row: the count is the page's
    let count = fields.count.unwrap_or(1).clamp(1, height.max(1));
    let rows = height / count;
    let [u0, u1] = fields.u;
    let [v0, v1] = fields.v;
    let scale = |byte: u8, from: f64, to: f64| (from + f64::from(byte) / 255.0 * (to - from)) as f32;

    (0..count)
        .map(|k| {
            let pixels = &rgba[k * rows * width * 4..(k + 1) * rows * width * 4];
            let (u, v) = pixels
                .as_chunks::<4>()
                .0
                .iter()
                .map(|&[red, green, _, alpha]| {
                    if alpha < 128 {
                        (f32::NAN, f32::NAN)
                    } else {
                        (scale(red, u0, u1), scale(green, v0, v1))
                    }
                })
                .unzip();

            FlowField {
                width,
                height: rows,
                u,
                v,
                bounds: fields.bounds,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_fields_one_under_the_other_are_read_apart() {
        // Two fields of one pixel each: the second transparent
        let rgba = [255, 0, 0, 255, 0, 0, 0, 0];
        let fields = fields_from_pixels(
            &rgba,
            1,
            &ImageFields {
                bounds: [0.0, 0.0, 1.0, 1.0],
                u: [-10.0, 10.0],
                v: [-20.0, 20.0],
                count: Some(2),
            },
        );

        assert_eq!((fields[0].u[0], fields[0].v[0]), (10.0, -20.0));
        assert!(fields[1].u[0].is_nan());
    }

    #[test]
    fn a_count_past_the_rows_gives_a_field_a_row() {
        let fields = ImageFields {
            bounds: [0.0, 0.0, 1.0, 1.0],
            u: [0.0, 1.0],
            v: [0.0, 1.0],
            count: Some(usize::MAX),
        };

        assert_eq!(fields_from_pixels(&[255; 8], 1, &fields).len(), 2);
    }
}
