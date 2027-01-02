//! Bytes in the words a task hands over (`isard_system::Output`), written and read back without a copy more.

/// `bytes` appended to `words`, the last word padded with zeros
pub(crate) fn push_bytes(words: &mut Vec<u64>, bytes: &[u8]) {
    let start = words.len();

    words.resize(start + bytes.len().div_ceil(8), 0);
    bytemuck::cast_slice_mut::<u64, u8>(&mut words[start..])[..bytes.len()].copy_from_slice(bytes);
}

/// The first `length` bytes of `words`, None if they hold fewer
#[cfg(any(feature = "fields", feature = "lidar", feature = "tiles3d"))]
pub(crate) fn bytes_of(words: &[u64], length: usize) -> Option<&[u8]> {
    bytemuck::cast_slice::<u64, u8>(words).get(..length)
}
