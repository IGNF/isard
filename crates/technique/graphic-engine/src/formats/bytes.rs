//! Bytes read within bounds, for the binary formats that come from the network (glTF, the 3D Tiles containers, the
//! implicit tiling's subtrees): slices and little-endian numbers past the end are an error or None, never a panic;
//! and the padding some writers leave after a JSON chunk.

use serde_json::Value;
use std::fmt;

/// Why bytes cannot be read
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// A number or a slice runs past the end of the bytes
    CutShort,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::CutShort => write!(f, "bytes cut short"),
        }
    }
}

impl std::error::Error for Error {}

/// The message of an error, for the decoders whose errors are text
impl From<Error> for String {
    fn from(error: Error) -> Self {
        error.to_string()
    }
}

/// A JSON chunk without the padding some writers leave (spaces, zeros)
#[must_use]
pub fn trim_padding(text: &[u8]) -> &[u8] {
    let end = text
        .iter()
        .rposition(|&b| b != 0 && !b.is_ascii_whitespace())
        .map_or(0, |i| i + 1);

    &text[..end]
}

/// `length` bytes from `start`, None if out of `bytes` (overflow included)
#[must_use]
pub fn slice(bytes: &[u8], start: usize, length: usize) -> Option<&[u8]> {
    bytes.get(start..start.checked_add(length)?)
}

/// The little-endian u32 at `offset`, as a usize
///
/// # Errors
///
/// Past the end of `bytes`
pub fn u32_at(bytes: &[u8], offset: usize) -> Result<usize, Error> {
    let b = slice(bytes, offset, 4).ok_or(Error::CutShort)?;

    Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

/// The little-endian u64 at `at`, None past the end (overflow included)
#[must_use]
pub fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    let b = slice(bytes, at, 8)?;

    Some(u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
}

/// A JSON index or count as usize (None if absent, negative or too large for this platform): the glTF's, the 3D Tiles
/// tables' and the implicit subtrees' alike
#[must_use]
pub fn index(v: &Value) -> Option<usize> {
    v.as_u64().and_then(|n| usize::try_from(n).ok())
}

/// Reads a range of a file's bytes where the file lies (an HTTP range request, a file on disk, memory): what the
/// readers of files read in place take (`sqlite`, a tile archive)
pub trait ReadBytes {
    /// `length` bytes from `offset`, fewer past the file's end
    ///
    /// # Errors
    ///
    /// Why they could not be read, as a sentence
    fn read_bytes(&self, offset: u64, length: u64) -> impl Future<Output = Result<Vec<u8>, String>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_within_bounds_only() {
        let bytes = [1, 0, 0, 0, 2, 0, 0, 0, 0];

        assert_eq!(u32_at(&bytes, 4), Ok(2));
        assert_eq!(u32_at(&bytes, 6), Err(Error::CutShort));
        assert_eq!(u64_at(&bytes, 0), Some(0x0000_0002_0000_0001));
        assert_eq!(u64_at(&bytes, 2), None);
        assert_eq!(slice(&bytes, usize::MAX, 2), None);
        assert_eq!(trim_padding(b"{} \0 "), b"{}");
    }
}
