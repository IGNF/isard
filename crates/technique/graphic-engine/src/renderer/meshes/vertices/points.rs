//! The vertices of points on the GPU, `STRIDE` bytes each, interleaved: x, y, z (f32, metres from their anchor), red,
//! green, blue and the class (u8), the intensity (u16), the return number and the number of returns (u8). A point
//! cloud's (`push`, its attributes as read) and a 3D tile's or a glTF's points (`of_points`: class 0, their normal
//! oct-encoded in the intensity, flagged in the returns).

use crate::formats::gltf::Points;

/// Bytes per vertex
pub const STRIDE: usize = 20;
/// Offset in a vertex of the red, green, blue and class bytes
pub const COLOR: usize = 12;
/// Offset in a vertex of the intensity (u16)
pub const INTENSITY: usize = 16;
/// Offset in a vertex of the return number and the number of returns (u8 each)
pub const RETURNS: usize = 18;

/// What a vertex holds besides its position
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Attributes {
    /// Red, green, blue (8 bits each; white for formats without colors)
    pub rgb: [u8; 3],
    /// ASPRS classification (2 ground, 6 building…)
    pub class: u8,
    /// Return intensity, as stored
    pub intensity: u16,
    /// Return number, number of returns
    pub returns: [u8; 2],
}

/// Appends a vertex
pub fn push(out: &mut Vec<u8>, position: [f32; 3], a: &Attributes) {
    for v in position {
        out.extend(v.to_le_bytes());
    }
    out.extend(a.rgb);
    out.push(a.class);
    out.extend(a.intensity.to_le_bytes());
    out.extend(a.returns);
}

/// The vertices of decoded points (a 3D tile's, a glTF's of mode 0), `STRIDE` bytes each: their RGB, their normal
/// oct-encoded in the intensity and flagged in the return number
#[must_use]
pub fn of_points(points: &Points) -> Vec<u8> {
    let mut out = Vec::with_capacity(points.colors.len() * STRIDE);

    for (i, (position, color)) in points
        .positions
        .as_chunks::<3>()
        .0
        .iter()
        .zip(&points.colors)
        .enumerate()
    {
        let normal = points.normals.get(i).map(|&n| oct_encode(n));
        let attributes = Attributes {
            rgb: [color[0], color[1], color[2]],
            class: 0,
            intensity: normal.map_or(0, u16::from_le_bytes),
            returns: [u8::from(normal.is_some()), 0],
        };

        push(&mut out, *position, &attributes);
    }

    out
}

/// Two bytes of a unit normal, oct-encoded (as 3D Tiles' `NORMAL_OCT16P`, which the shaders decode)
#[must_use]
pub fn oct_encode(n: [f32; 3]) -> [u8; 2] {
    let l1 = n[0].abs() + n[1].abs() + n[2].abs();

    if l1 <= 0.0 {
        return [128, 128];
    }

    let (mut x, mut y) = (n[0] / l1, n[1] / l1);

    if n[2] < 0.0 {
        (x, y) = ((1.0 - y.abs()) * x.signum(), (1.0 - x.abs()) * y.signum());
    }

    let byte = |v: f32| ((v * 0.5 + 0.5) * 255.0).round().clamp(0.0, 255.0) as u8;

    [byte(x), byte(y)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_carry_their_normals() {
        let tile = Points {
            positions: vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0],
            colors: vec![[10, 20, 30, 255], [40, 50, 60, 128]],
            normals: vec![[0.0, 0.0, 1.0], [1.0, 0.0, 0.0]],
        };
        let v = of_points(&tile);

        assert_eq!(v.len(), 2 * STRIDE);
        assert_eq!(&v[COLOR..COLOR + 4], &[10, 20, 30, 0]);
        assert_eq!(v[RETURNS], 1);
        // Straight up: the middle of the octahedron's square
        assert_eq!([v[INTENSITY], v[INTENSITY + 1]], oct_encode([0.0, 0.0, 1.0]));
        assert_eq!(oct_encode([0.0, 0.0, 1.0]), [128, 128]);

        let plain = of_points(&Points {
            normals: Vec::new(),
            ..tile
        });

        assert_eq!(plain[RETURNS], 0);
    }

    #[test]
    fn a_vertex_is_laid_out_as_the_shader_reads_it() {
        let mut out = Vec::new();

        push(
            &mut out,
            [1.0, 2.0, 3.0],
            &Attributes {
                rgb: [1, 2, 3],
                class: 6,
                intensity: 0x0102,
                returns: [1, 2],
            },
        );

        assert_eq!(out.len(), STRIDE);
        assert_eq!(&out[COLOR..COLOR + 4], &[1, 2, 3, 6]);
        assert_eq!(&out[INTENSITY..INTENSITY + 2], &[2, 1]);
        assert_eq!(&out[RETURNS..RETURNS + 2], &[1, 2]);
    }
}
