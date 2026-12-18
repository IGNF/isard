//! The `ImageDecode` port: an encoded image (PNG, JPEG, WebP) decoded off the frame's thread, through the browser's
//! `createImageBitmap` (`web`), isard's own decoding threads natively (`native`), or an application's.
//!
//! The encoded image and the decoded one stay where the platform holds them: the response's `Blob` handed to
//! `createImageBitmap` and the `ImageBitmap` it gives never cross the WebAssembly memory; natively both are bytes.
//! A decoded image is straight alpha, its colors as they are (no color space conversion): the shaders blend it.
//!
//! A raster tile may also have its four edges read (`edges`), where its server pads it with white past its coverage:
//! in a browser by the page's decoding workers, natively by the decoding thread, never on the frame's thread.

use std::fmt;

/// Decodes encoded images
pub trait ImageDecode {
    /// An encoded image, where the platform holds it: the browser's `Blob`, bytes natively
    type Encoded;
    /// A decoded image, where the platform holds it: the browser's `ImageBitmap`, RGBA8 pixels natively
    type Image;

    /// `encoded` decoded at `size` (`DecodeSize`): its own, or a square (another size resized), its edges read too
    /// where the platform reads them off the frame's thread (`Decoded::edges` None where it cannot)
    ///
    /// # Errors
    ///
    /// The bytes are not an image the platform reads, or the decoding was cancelled
    fn decode(
        &self,
        encoded: Self::Encoded,
        size: DecodeSize,
    ) -> impl Future<Output = Result<Decoded<Self::Image>, DecodeError>>;

    /// `encoded` decoded into `side` × `side` RGBA8 pixels in the module's memory (`DecodeSize::Pixels`), for data
    /// written in an image's colors (a relief's altitudes): the browser's decoding workers read them, else the page
    ///
    /// # Errors
    ///
    /// The bytes are not an image the platform reads, or the decoding was cancelled
    fn decode_pixels(&self, encoded: Self::Encoded, side: u32) -> impl Future<Output = Result<Vec<u8>, DecodeError>>;
}

/// The size an image is decoded at, and whether its edges are read: only a square has edges to read
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeSize {
    /// Its own size (a model's texture)
    Own,
    /// `side` × `side` pixels, another size resized (a raster tile)
    Square(u32),
    /// `side` × `side` pixels, its four edges' pixels read too (`edges`): a raster tile its server may pad with white
    SquareWithEdges(u32),
    /// `side` × `side` pixels, another size resized to the nearest pixel: colors read as data (a relief's altitudes),
    /// where a color interpolated between two would be another value
    Pixels(u32),
    /// `width` × `height` pixels, another size resized: a source image of another grid's tile, at the size its plan
    /// gives it (a WMS may answer at another size than asked)
    Sized(u32, u32),
}

impl DecodeSize {
    /// The width and height asked for; None at the image's own size
    #[must_use]
    pub const fn dimensions(self) -> Option<(u32, u32)> {
        match self {
            Self::Own => None,
            Self::Square(side) | Self::SquareWithEdges(side) | Self::Pixels(side) => Some((side, side)),
            Self::Sized(width, height) => Some((width, height)),
        }
    }

    /// Whether its edges are read
    #[must_use]
    pub const fn reads_edges(self) -> bool {
        matches!(self, Self::SquareWithEdges(_))
    }
}

/// A decoded image, and its edges when asked for
pub struct Decoded<I> {
    /// The image, straight alpha
    pub image: I,
    /// Its four edges' pixels (`edges`), when asked for and read
    pub edges: Option<Vec<u8>>,
}

/// Why an image could not be decoded
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DecodeError {
    /// Its bytes are not an image the platform reads (or no decoder is left to read them), with why
    Unreadable(String),
    /// Cancelled by its caller (the tile no longer wanted)
    Aborted,
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable(why) => write!(f, "not an image ({why})"),
            Self::Aborted => f.write_str("aborted"),
        }
    }
}

impl std::error::Error for DecodeError {}

/// The four edges of an image (RGBA8, `side` × `side`, rows from the top): the top row and the bottom row from the
/// left, the left column and the right column from the top, `side` RGBA8 pixels each; empty for fewer pixels. The
/// browser's decoding worker reads the same from its canvas (`decoder.worker.ts`, `imageEdges`)
#[must_use]
pub fn edges(rgba: &[u8], side: usize) -> Vec<u8> {
    if side == 0 || rgba.len() < side * side * 4 {
        return Vec::new();
    }

    let pixel = |x: usize, y: usize| &rgba[(y * side + x) * 4..(y * side + x + 1) * 4];
    let last = side - 1;
    let mut edges = Vec::with_capacity(side * 16);

    edges.extend_from_slice(&rgba[..side * 4]);
    edges.extend_from_slice(&rgba[last * side * 4..side * side * 4]);
    (0..side).for_each(|y| edges.extend_from_slice(pixel(0, y)));
    (0..side).for_each(|y| edges.extend_from_slice(pixel(last, y)));

    edges
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_edges_are_the_top_and_bottom_rows_then_the_left_and_right_columns() {
        // 3 × 3, each pixel's red its index
        let rgba: Vec<u8> = (0..9u8).flat_map(|i| [i, 0, 0, 255]).collect();
        let reds: Vec<u8> = edges(&rgba, 3).as_chunks::<4>().0.iter().map(|p| p[0]).collect();

        assert_eq!(reds, [0, 1, 2, 6, 7, 8, 0, 3, 6, 2, 5, 8]);
    }

    #[test]
    fn an_image_smaller_than_its_side_has_no_edges() {
        let rgba = [0; 9 * 4];

        assert_eq!(edges(&rgba, 4), Vec::<u8>::new());
        assert_eq!(edges(&[], 0), Vec::<u8>::new());
    }
}
