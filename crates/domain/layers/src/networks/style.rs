//! Domain · networks — a network's style as `setNetworkStyle` gives it (25 floats); does not know how it is drawn.

use isard_data::style::layer::stops_of;

/// Floats of a style for `setNetworkStyle`
const STYLE_FLOATS: usize = 25;

/// How a network layer is drawn (`setNetworkStyle`)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NetworkStyle {
    /// CSS pixels, as zoom stops (zooms, then values)
    pub width: [[f32; 4]; 2],
    /// Width of the halo, CSS pixels as zoom stops, 0 for none
    pub halo: [[f32; 4]; 2],
    /// Values above are drawn as unreached
    pub max: f32,
    /// Darker line every `contour` value units, 0 for none
    pub contour: f32,
    /// Opacity of the lines, 0-1
    pub opacity: f32,
    /// Opacity of the halo, 0-1
    pub halo_opacity: f32,
    /// Color of the unreached parts, RGBA 0-1
    pub unreached: [f32; 4],
    /// Share of the maximum over which the colors fade out before it
    pub fade: f32,
}

impl NetworkStyle {
    /// From the floats of `setNetworkStyle`
    #[must_use]
    pub fn from_floats(s: &[f32]) -> Option<Self> {
        let s: &[f32; STYLE_FLOATS] = s.get(..STYLE_FLOATS)?.try_into().ok()?;

        Some(Self {
            width: stops_of(&s[0..8])?,
            halo: stops_of(&s[8..16])?,
            max: s[16],
            contour: s[17],
            opacity: s[18],
            halo_opacity: s[19],
            unreached: [s[20], s[21], s[22], s[23]],
            fade: s[24],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_read_25_floats() {
        let mut f: Vec<f32> = (0..25).map(|i| i as f32).collect();
        let s = NetworkStyle::from_floats(&f).unwrap();

        assert_eq!(s.width, [[0.0, 1.0, 2.0, 3.0], [4.0, 5.0, 6.0, 7.0]]);
        assert_eq!(s.halo[1], [12.0, 13.0, 14.0, 15.0]);
        assert_eq!((s.max, s.contour, s.opacity, s.halo_opacity), (16.0, 17.0, 18.0, 19.0));
        assert_eq!(s.unreached, [20.0, 21.0, 22.0, 23.0]);
        assert_eq!(s.fade.to_bits(), 24f32.to_bits());
        f.pop();
        assert!(NetworkStyle::from_floats(&f).is_none());
    }
}
