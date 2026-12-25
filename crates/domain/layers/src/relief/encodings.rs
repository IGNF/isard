//! Altitudes encoded in the colors of PNG tiles: Terrarium (Mapzen, the Terrain Tiles of AWS) and Terrain-RGB
//! (Mapbox, `MapTiler`). The platform decodes the PNG into pixels (`isard_system::ImageDecode`, `DecodeSize::Pixels`:
//! straight alpha, no color management); their colors are turned into altitudes here, as `MapLibre` reads its
//! `DEMData`.

/// How the colors of a tile's pixels encode its altitudes
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    /// `R × 256 + G + B / 256 - 32768`
    Terrarium,
    /// Terrain-RGB: `(R × 65536 + G × 256 + B) / 10 - 10000`
    Mapbox,
}

impl Encoding {
    /// What a pixel's red, green and blue bytes are multiplied by, and the constant added: its altitude (metres). The
    /// one statement of each encoding, read here and by what cuts a raster layer by another's altitudes on the GPU
    /// (`isard_graphic_engine::renderer::draping::AltitudeRange`)
    #[must_use]
    pub const fn weights(self) -> [f64; 4] {
        match self {
            Self::Terrarium => [256.0, 1.0, 1.0 / 256.0, -32768.0],
            Self::Mapbox => [6553.6, 25.6, 0.1, -10000.0],
        }
    }
}

/// The altitudes (metres, rows from the north) of RGBA pixels in `encoding`; those below `floor` raised to it (the sea
/// floor of a worldwide model flattened at sea level)
#[must_use]
pub fn altitudes(rgba: &[u8], encoding: Encoding, floor: Option<f32>) -> Vec<f32> {
    let floor = floor.map_or(f64::NEG_INFINITY, f64::from);
    let [red, green, blue, constant] = encoding.weights();
    let altitude = |[r, g, b, _]: [u8; 4]| f64::from(r) * red + f64::from(g) * green + f64::from(b) * blue + constant;

    rgba.as_chunks::<4>()
        .0
        .iter()
        .map(|&pixel| altitude(pixel).max(floor) as f32)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terrarium_and_terrain_rgb_and_their_floor() {
        // 0 m, Mont Blanc (32768 + 4808 = 146 × 256 + 200), the floor of an ocean
        let rgba = [128, 0, 0, 255, 146, 200, 128, 255, 100, 0, 0, 255];

        assert_eq!(altitudes(&rgba, Encoding::Terrarium, None), [0.0, 4808.5, -7168.0]);
        assert_eq!(altitudes(&rgba, Encoding::Terrarium, Some(0.0)), [0.0, 4808.5, 0.0]);

        // 0 m is 100000 = 1 × 65536 + 134 × 256 + 160
        let rgba = [1, 134, 160, 255, 1, 134, 170, 255];
        let heights = altitudes(&rgba, Encoding::Mapbox, None);

        assert!(heights[0].abs() < 1e-3 && (heights[1] - 1.0).abs() < 1e-3);
    }
}
