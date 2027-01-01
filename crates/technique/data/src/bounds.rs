//! How much memory a file may make a reader take. A file from the network announces its sizes (a tile's pixels, a
//! texture's levels, a compressed stream's length): a few damaged bytes, or a file made for it, would otherwise ask for
//! terabytes. Every reader checks such a size here before it allocates, and inflates through `read_to_end`.

use std::fmt;
use std::io::Read;

/// The most bytes one piece of a file decodes into (a raster's tile or block, a texture's level, a database's value).
/// It trades the largest piece that is read against what a file of a few bytes can take: 256 MB hold a tile of
/// 8192 × 8192 pixels in RGBA, sixteen times the area of the largest usual ones (2048 × 2048)
pub const MAX_DECODED_BYTES: usize = 1 << 28;

/// How many times its compressed size a stream longer than `MAX_DECODED_BYTES` may inflate to: repetitive text and
/// tables padded with spaces reach some tens, deflate itself 1032, which only a file made for it approaches
const MAX_INFLATION: usize = 64;

/// A size past what a reader allocates
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooLarge;

impl fmt::Display for TooLarge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "more than {} MB in one piece", MAX_DECODED_BYTES >> 20)
    }
}

impl std::error::Error for TooLarge {}

/// The message of the error, for the readers whose errors are text
impl From<TooLarge> for String {
    fn from(error: TooLarge) -> Self {
        error.to_string()
    }
}

/// The bytes of a piece, the product of `factors` (its width, its height, its bytes a pixel)
///
/// # Errors
///
/// Past `MAX_DECODED_BYTES`, overflow included
pub fn decoded_size(factors: &[usize]) -> Result<usize, TooLarge> {
    factors
        .iter()
        .try_fold(1_usize, |size, &factor| size.checked_mul(factor))
        .filter(|&size| size <= MAX_DECODED_BYTES)
        .ok_or(TooLarge)
}

/// The most bytes a piece made from `source` bytes of a file may take: `MAX_DECODED_BYTES`, or `MAX_INFLATION` times
/// its source for a larger one
#[must_use]
pub fn inflation_limit(source: usize) -> usize {
    MAX_DECODED_BYTES.max(source.saturating_mul(MAX_INFLATION))
}

/// All that `decoder` inflates of a stream of `compressed` bytes
///
/// # Errors
///
/// The stream does not inflate, or inflates past its `inflation_limit`
pub fn read_to_end(decoder: impl Read, compressed: usize) -> Result<Vec<u8>, String> {
    read_within(decoder, inflation_limit(compressed))
}

/// `read_to_end`, up to `limit` bytes
fn read_within(decoder: impl Read, limit: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();

    // One byte more than allowed tells a stream that goes on from one that ends there
    decoder
        .take((limit as u64).saturating_add(1))
        .read_to_end(&mut out)
        .map_err(|error| error.to_string())?;

    if out.len() > limit {
        return Err("a stream that inflates out of proportion".to_owned());
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_piece_is_as_large_as_its_factors_up_to_the_limit() {
        assert_eq!(decoded_size(&[256, 256, 4]), Ok(262_144));
        assert_eq!(decoded_size(&[8192, 8192, 4]), Ok(MAX_DECODED_BYTES));
        assert_eq!(decoded_size(&[8192, 8193, 4]), Err(TooLarge));
        // A product that wraps to 0, on 32 bits as on 64
        assert_eq!(decoded_size(&[usize::MAX / 2 + 1, 2]), Err(TooLarge));
        assert_eq!(decoded_size(&[usize::MAX, 0]), Ok(0));
    }

    #[test]
    fn a_large_stream_may_inflate_in_proportion() {
        assert_eq!(inflation_limit(10), MAX_DECODED_BYTES);
        // 8 MB, 64 times: 512 MB
        assert_eq!(inflation_limit(1 << 23), 1 << 29);
        assert_eq!(inflation_limit(usize::MAX), usize::MAX);
    }

    #[test]
    fn a_stream_past_its_limit_is_an_error() {
        assert_eq!(read_within(std::io::repeat(7).take(10), 10), Ok(vec![7; 10]));
        assert!(read_within(std::io::repeat(7), 10).is_err());
    }
}
