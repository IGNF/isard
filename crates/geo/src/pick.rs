//! Picking: what is under a screen point, from the pixels of a picking pass read back around it. Each pickable layer
//! drawn there gives its features the color of their number + 1 (24 bits, little end in red) and its ordinal in alpha
//! (`hit`); within the radius, the feature nearest to the cursor wins. The block of pixels and the cursor are in
//! device pixels, in the target's rows (from the top on WebGPU, from the bottom on WebGL2: both the same way)

/// The pixels read back around the cursor: the block (x0, y0, width, height), the cursor and the radius
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    /// Its first column
    pub x0: i32,
    /// Its first row
    pub y0: i32,
    /// Its width (pixels)
    pub width: i32,
    /// Its height (pixels)
    pub height: i32,
    /// The cursor's pixel
    pub cursor: (i32, i32),
    /// Pixels from the cursor a feature is picked at
    pub radius: i32,
}

impl Block {
    /// The block around `cursor` (device pixels) inside a canvas of `size`, within `radius` device pixels (no larger
    /// than the canvas's diagonal, 0 if not a number)
    #[must_use]
    pub fn around(cursor: (i32, i32), radius: f64, size: (i32, i32)) -> Self {
        let ((x0, y0, width, height), radius) = block_around(cursor, radius, size);

        Self {
            x0,
            y0,
            width,
            height,
            cursor,
            radius,
        }
    }

    /// Bytes of its pixels (RGBA8)
    #[must_use]
    pub fn bytes(&self) -> usize {
        (self.width * self.height * 4) as usize
    }

    /// The hit in its pixels (`width × height` RGBA rows): the layer of the ordinal in `layers` (from 1) and the
    /// feature's index; None where nothing was drawn near enough
    #[must_use]
    pub fn hit(&self, pixels: &[u8], layers: &[u32]) -> Option<(u32, u32)> {
        let rect = (self.x0, self.y0, self.width, self.height);
        let [r, g, b, layer] = nearest(pixels, rect, self.cursor, self.radius)?;
        let id = u32::from(r) | u32::from(g) << 8 | u32::from(b) << 16;

        if layer == 0 || id == 0 {
            return None;
        }

        Some((*layers.get(usize::from(layer) - 1)?, id - 1))
    }
}

/// The pixel nearest to the cursor within `radius` that holds a feature (alpha not 0); `block`: x0, y0, width,
/// height of the pixels (RGBA rows, in the target's order)
#[must_use]
pub fn nearest(pixels: &[u8], block: (i32, i32, i32, i32), cursor: (i32, i32), radius: i32) -> Option<[u8; 4]> {
    let (x0, y0, w, _) = block;
    let w = i64::from(w.max(1));
    // Squared distances in i64: a radius of 50 000 pixels squared is past i32
    let radius = i64::from(radius);
    let mut best: Option<(i64, [u8; 4])> = None;

    for (k, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
        let (i, j) = (k as i64 % w + i64::from(x0), k as i64 / w + i64::from(y0));
        let squared = (i - i64::from(cursor.0)).pow(2) + (j - i64::from(cursor.1)).pow(2);

        if pixel[3] != 0 && squared <= radius * radius && best.is_none_or(|(nearest, _)| squared < nearest) {
            best = Some((squared, *pixel));
        }
    }

    best.map(|(_, pixel)| pixel)
}

/// The block of pixels around the cursor (device pixels, in the target's rows) inside a canvas of `size`, and the radius in device
/// pixels: `radius` (device pixels) no larger than the canvas's diagonal, 0 if not a number
#[must_use]
pub fn block_around(cursor: (i32, i32), radius: f64, size: (i32, i32)) -> ((i32, i32, i32, i32), i32) {
    let diagonal = f64::from(size.0).hypot(f64::from(size.1)).ceil();
    let r = radius.max(0.0).min(diagonal).round() as i32;
    let (px, py) = cursor;
    let (x0, y0) = (px.saturating_sub(r).max(0), py.saturating_sub(r).max(0));
    let (x1, y1) = (
        px.saturating_add(r).min(size.0 - 1),
        py.saturating_add(r).min(size.1 - 1),
    );

    ((x0, y0, x1 - x0 + 1, y1 - y0 + 1), r)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nearest_hit_within_the_radius_wins() {
        // A 3 × 3 block from (10, 20), the cursor in its middle
        let mut pixels = vec![0u8; 9 * 4];

        // A corner (distance² 2) and the pixel right of the cursor (distance² 1)
        pixels[0..4].copy_from_slice(&[1, 0, 0, 1]);
        pixels[5 * 4..6 * 4].copy_from_slice(&[2, 0, 0, 1]);
        assert_eq!(nearest(&pixels, (10, 20, 3, 3), (11, 21), 1), Some([2, 0, 0, 1]));
        // Radius 0: the cursor's pixel only, empty
        assert_eq!(nearest(&pixels, (10, 20, 3, 3), (11, 21), 0), None);

        let block = Block {
            x0: 10,
            y0: 20,
            width: 3,
            height: 3,
            cursor: (11, 21),
            radius: 1,
        };

        // Feature 2 (id 2 = index 1) of the first layer drawn
        assert_eq!(block.hit(&pixels, &[7, 9]), Some((7, 1)));
        assert_eq!(block.bytes(), 36);
        // An ordinal past the layers drawn: no hit
        pixels[5 * 4 + 3] = 5;
        assert_eq!(block.hit(&pixels, &[7, 9]), None);
    }

    #[test]
    fn the_radius_stays_within_the_canvas() {
        let size = (300, 200);

        assert_eq!(block_around((10, 20), 2.0, size), ((8, 18, 5, 5), 2));
        // Clipped at the edges of the canvas
        assert_eq!(block_around((0, 199), 3.0, size), ((0, 196, 4, 4), 3));
        // Infinite, huge, negative or not a number: at most the diagonal, the block the canvas at most
        for radius in [f64::INFINITY, 1e12, 50_000.0] {
            let ((x0, y0, w, h), r) = block_around((150, 100), radius, size);

            assert_eq!((x0, y0, w, h, r), (0, 0, 300, 200, 361), "{radius}");
        }
        assert_eq!(block_around((10, 20), f64::NAN, size), ((10, 20, 1, 1), 0));
        assert_eq!(block_around((10, 20), -4.0, size), ((10, 20, 1, 1), 0));

        // A radius whose square is past i32 still finds the pixel
        let mut pixels = vec![0u8; 4];

        pixels[3] = 1;
        assert_eq!(
            nearest(&pixels, (0, 0, 1, 1), (40_000, 40_000), 60_000),
            Some([0, 0, 0, 1])
        );
        assert_eq!(nearest(&pixels, (0, 0, 1, 1), (40_000, 40_000), 50_000), None);
    }
}
