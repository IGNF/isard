//! Byte helpers shared by the content decoders and the implicit tiling: the padding of the JSON chunks, slices and
//! little-endian numbers read within bounds.

/// A JSON chunk without the padding some writers leave (spaces, zeros)
pub(crate) fn trim_padding(text: &[u8]) -> &[u8] {
    let end = text
        .iter()
        .rposition(|&b| b != 0 && !b.is_ascii_whitespace())
        .map_or(0, |i| i + 1);

    &text[..end]
}

/// `length` bytes from `start`, None if out of `bytes` (overflow included)
pub(crate) fn slice(bytes: &[u8], start: usize, length: usize) -> Option<&[u8]> {
    bytes.get(start..start.checked_add(length)?)
}

/// The little-endian u32 at `offset`, as a usize; an error past the end
pub(crate) fn u32_at(bytes: &[u8], offset: usize) -> Result<usize, String> {
    let b = slice(bytes, offset, 4).ok_or("truncated tile")?;

    Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

/// The little-endian u64 at `at`, None past the end (overflow included)
pub(crate) fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    let b = slice(bytes, at, 8)?;

    Some(u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
}
